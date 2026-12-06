import React, { useState } from 'react';
import WasmQrCode from '../../../components/common/WasmQrCode';
import {
  Box,
  Card,
  CardContent,
  Typography,
  Button,
  TextField,
  Alert,
  Dialog,
  DialogTitle,
  DialogContent,
  DialogActions,
  Grid,
  Chip,
  Paper,
  IconButton,
  Divider,
} from '@mui/material';
import {
  Security as SecurityIcon,
  QrCode as QrCodeIcon,
  Refresh as RefreshIcon,
  ContentCopy as CopyIcon,
} from '@mui/icons-material';
import { ApiNotificationSeverity, emitApiNotification } from '../../../utils/apiNotifications';
import {
  useTwoFactorStatus,
  useSetupTwoFactor,
  useEnableTwoFactor,
  useDisableTwoFactor,
  useRegenerateBackupCodes,
} from '../hooks/useTwoFactorQueries';
import { errorMessage } from '../../../utils/errorMessage';
import {
  BACKUP_CODE_LENGTH,
  isCompleteTotpCode,
  sanitizeTotpCode,
  TOTP_CODE_LENGTH,
} from '../utils/twoFactorCode';
import { useTranslation } from '../../../i18n';
import { statusLabel } from '../../../i18n/statusLabel';
import { useIsPhone } from '../../../hooks/useIsPhone';

interface TwoFactorSetupProps {
  onSetupComplete?: () => void;
}

const TwoFactorSetup: React.FC<TwoFactorSetupProps> = ({ onSetupComplete }) => {
  const { t } = useTranslation('auth');
  // Phones get full-screen dialogs: the QR code, setup key and code field
  // otherwise squeeze into a scrolling modal with the keyboard up.
  const fullScreen = useIsPhone();
  const { data: twoFactorStatus } = useTwoFactorStatus();
  const setupMutation = useSetupTwoFactor();
  const enableMutation = useEnableTwoFactor();
  const disableMutation = useDisableTwoFactor();
  const regenerateMutation = useRegenerateBackupCodes();
  const [setupData, setSetupData] = useState<{
    secret: string;
    qr_code_url: string;
    challenge_code: string;
  } | null>(null);
  // Codes minted by the enable call — the only set that actually works.
  const [enableBackupCodes, setEnableBackupCodes] = useState<string[]>([]);
  const [verificationCode, setVerificationCode] = useState('');
  const [setupPassword, setSetupPassword] = useState('');
  const [disablePassword, setDisablePassword] = useState('');
  const [disableCode, setDisableCode] = useState('');
  const [showSetupDialog, setShowSetupDialog] = useState(false);
  const [showDisableDialog, setShowDisableDialog] = useState(false);
  const [showRegenerateDialog, setShowRegenerateDialog] = useState(false);
  const [newBackupCodes, setNewBackupCodes] = useState<string[]>([]);
  const [regeneratePassword, setRegeneratePassword] = useState('');
  const [regenerateCode, setRegenerateCode] = useState('');
  const loading =
    setupMutation.isPending ||
    enableMutation.isPending ||
    disableMutation.isPending ||
    regenerateMutation.isPending;

  const closeSetup = () => {
    setShowSetupDialog(false);
    setSetupData(null);
    setVerificationCode('');
    setSetupPassword('');
    setupMutation.reset();
    enableMutation.reset();
  };

  const handleSetup2FA = async () => {
    if (!setupPassword) return;
    try {
      const data = await setupMutation.mutateAsync(setupPassword);
      setSetupData(data);
      setShowSetupDialog(true);
    } catch (error) {
      showSnackbar(errorMessage(error, t('twoFactorSetup.enableFailed')), 'error');
    } finally {
      setupMutation.reset();
    }
  };

  const handleEnable2FA = async () => {
    if (!verificationCode.trim()) {
      showSnackbar(t('twoFactorSetup.enterVerificationCode'), 'warning');
      return;
    }
    if (!setupData) {
      showSnackbar(t('twoFactorSetup.setupExpired'), 'warning');
      return;
    }

    try {
      const result = await enableMutation.mutateAsync({
        code: verificationCode,
        challengeCode: setupData.challenge_code,
        password: setupPassword,
      });
      closeSetup();
      setEnableBackupCodes(result.backup_codes);
      showSnackbar(t('twoFactorSetup.enabled'), 'success');
      onSetupComplete?.();
    } catch (error) {
      showSnackbar(errorMessage(error, t('twoFactorSetup.enableFailed')), 'error');
    } finally {
      enableMutation.reset();
    }
  };

  const closeDisable = () => {
    setShowDisableDialog(false);
    setDisablePassword('');
    setDisableCode('');
    disableMutation.reset();
  };

  const handleDisable2FA = async () => {
    if (!disablePassword) {
      showSnackbar(t('security.enterCurrentPassword'), 'warning');
      return;
    }
    if (!disableCode.trim()) {
      showSnackbar(t('twoFactorSetup.enterCurrentCode'), 'warning');
      return;
    }

    try {
      await disableMutation.mutateAsync({
        code: disableCode.trim(),
        password: disablePassword,
      });
      closeDisable();
      showSnackbar(t('twoFactorSetup.disabled'), 'success');
      onSetupComplete?.();
    } catch (error) {
      console.error('Failed to disable 2FA:', error);
      showSnackbar(errorMessage(error, t('twoFactorSetup.disableFailed')), 'error');
    } finally {
      disableMutation.reset();
    }
  };

  const closeRegenerate = () => {
    setShowRegenerateDialog(false);
    setRegeneratePassword('');
    setRegenerateCode('');
    regenerateMutation.reset();
  };

  const handleRegenerateCodes = async () => {
    if (!regeneratePassword) {
      showSnackbar(t('security.enterCurrentPassword'), 'warning');
      return;
    }
    if (!regenerateCode.trim()) {
      showSnackbar(t('twoFactorSetup.enterCurrentCode'), 'warning');
      return;
    }

    try {
      const data = await regenerateMutation.mutateAsync({
        code: regenerateCode,
        password: regeneratePassword,
      });
      setNewBackupCodes(data.backup_codes);
      closeRegenerate();
      showSnackbar(t('twoFactorSetup.regenerated'), 'success');
    } catch (error) {
      console.error('Failed to regenerate backup codes:', error);
      showSnackbar(errorMessage(error, t('twoFactorSetup.regenerateFailed')), 'error');
    } finally {
      regenerateMutation.reset();
    }
  };

  const copyToClipboard = (text: string) => {
    navigator.clipboard.writeText(text).then(() => {
      showSnackbar(t('notifications:toast.copied'), 'success');
    }).catch(() => {
      showSnackbar(t('notifications:toast.copyFailed'), 'error');
    });
  };

  const showSnackbar = (message: string, severity: ApiNotificationSeverity) => {
    emitApiNotification({ message, severity });
  };

  if (!twoFactorStatus) {
    return (
      <Box sx={{ display: 'flex', justifyContent: 'center', p: 4 }}>
        <Typography>{t('twoFactorSetup.loadingStatus')}</Typography>
      </Box>
    );
  }

  return (
    <Box>
      <Card>
        <CardContent sx={{ p: { xs: 2, sm: 3 }, '&:last-child': { pb: { xs: 2, sm: 3 } } }}>
          <Box sx={{ display: 'flex', justifyContent: 'space-between', alignItems: 'flex-start', flexWrap: 'wrap', gap: 1.5, mb: { xs: 2, sm: 3 } }}>
            <Box sx={{ minWidth: 0 }}>
              <Typography variant="h6" component="h3" sx={{ fontWeight: 600, display: 'flex', alignItems: 'center', gap: 1 }}>
                <SecurityIcon />
                {t('twoFactor.title')}
              </Typography>
              <Typography variant="body2" sx={{
                color: "text.secondary"
              }}>
                {t('twoFactorSetup.subtitle')}
              </Typography>
            </Box>
            <Chip
              label={statusLabel(t, 'generic', twoFactorStatus.enabled ? 'enabled' : 'disabled')}
              color={twoFactorStatus.enabled ? 'success' : 'default'}
              variant={twoFactorStatus.enabled ? 'filled' : 'outlined'}
              sx={{ flexShrink: 0 }}
            />
          </Box>

          <Divider sx={{ mb: { xs: 2, sm: 3 } }} />

          {!twoFactorStatus.enabled ? (
            <Box sx={{ textAlign: 'center', py: { xs: 1, sm: 4 } }}>
              <SecurityIcon sx={{ fontSize: { xs: 48, sm: 64 }, color: 'text.secondary', mb: { xs: 1, sm: 2 } }} />
              <Typography variant="subtitle1" gutterBottom sx={{
                color: "text.secondary",
                fontWeight: 600
              }}>
                {t('twoFactorSetup.notEnabled')}
              </Typography>
              <Typography
                variant="body2"
                sx={{
                  color: "text.secondary",
                  mb: 3
                }}>
                {t('twoFactorSetup.notEnabledHint')}
              </Typography>
              <TextField
                fullWidth
                type="password"
                autoComplete="current-password"
                label={t('security.currentPassword')}
                helperText={t('twoFactorSetup.passwordHint')}
                value={setupPassword}
                onChange={(event) => setSetupPassword(event.target.value)}
                disabled={loading || showSetupDialog}
                sx={{ mb: 2 }}
              />
              <Button
                variant="contained"
                onClick={handleSetup2FA}
                disabled={loading || !setupPassword}
                startIcon={<QrCodeIcon />}
                sx={{ width: { xs: '100%', sm: 'auto' } }}
              >
                {loading ? t('twoFactorSetup.settingUp') : t('twoFactorSetup.setup')}
              </Button>
            </Box>
          ) : (
            <Box>
              <Alert severity="success" sx={{ mb: 3 }}>
                <Typography variant="body2">
                  <strong>{t('twoFactorSetup.enabledBanner')}</strong>{' '}
                  {t('twoFactorSetup.enabledBannerDetail')}
                </Typography>
              </Alert>

              <Grid container spacing={{ xs: 2, sm: 3 }}>
                <Grid size={{ xs: 12, sm: 6 }}>
                  <Paper sx={{ p: 2, border: '1px solid', borderColor: 'divider' }}>
                    <Typography variant="subtitle1" sx={{ fontWeight: 600, mb: 2 }}>
                      {t('twoFactorSetup.backupCodesTitle')}
                    </Typography>
                    <Typography
                      variant="body2"
                      sx={{
                        color: "text.secondary",
                        mb: 2
                      }}>
                      {t('twoFactorSetup.codesRemaining', { count: twoFactorStatus.backup_codes_remaining })}
                    </Typography>
                    <Button
                      variant="outlined"
                      size="small"
                      startIcon={<RefreshIcon />}
                      onClick={() => setShowRegenerateDialog(true)}
                      sx={{ width: { xs: '100%', sm: 'auto' } }}
                    >
                      {t('twoFactorSetup.generateNewCodes')}
                    </Button>
                  </Paper>
                </Grid>
                <Grid size={{ xs: 12, sm: 6 }}>
                  <Paper sx={{ p: 2, border: '1px solid', borderColor: 'divider' }}>
                    <Typography variant="subtitle1" sx={{ fontWeight: 600, mb: 2 }}>
                      {t('twoFactorSetup.disableTitle')}
                    </Typography>
                    <Typography
                      variant="body2"
                      sx={{
                        color: "text.secondary",
                        mb: 2
                      }}>
                      {t('twoFactorSetup.disableHint')}
                    </Typography>
                    <Button
                      variant="outlined"
                      size="small"
                      color="error"
                      onClick={() => setShowDisableDialog(true)}
                      sx={{ width: { xs: '100%', sm: 'auto' } }}
                    >
                      {t('twoFactorSetup.disableTitle')}
                    </Button>
                  </Paper>
                </Grid>
              </Grid>
            </Box>
          )}
        </CardContent>
      </Card>
      {/* Setup 2FA Dialog */}
      <Dialog open={showSetupDialog} onClose={closeSetup} maxWidth="sm" fullWidth fullScreen={fullScreen}>
        <DialogTitle>{t('twoFactorEnrollment.title')}</DialogTitle>
        <DialogContent>
          {setupData && (
            <Box sx={{ mt: 1 }}>
              <Typography variant="body1" sx={{ mb: 2 }}>
                {t('twoFactorSetup.stepInstall')}
              </Typography>
              {fullScreen ? (
                <>
                  <Typography variant="body1" sx={{ mb: 1 }}>
                    {t('twoFactorSetup.manualEntry')}
                  </Typography>
                  <Paper sx={{ p: 2, bgcolor: 'var(--hotel-surface-sunken)', mb: 2.5 }}>
                    <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
                      <Typography variant="body2" sx={{ fontFamily: 'monospace', flexGrow: 1, minWidth: 0, overflowWrap: 'anywhere' }}>
                        {setupData.secret}
                      </Typography>
                      <IconButton size="small" onClick={() => copyToClipboard(setupData.secret)} aria-label={t('twoFactorSetup.copySetupKey')}>
                        <CopyIcon fontSize="small" />
                      </IconButton>
                    </Box>
                  </Paper>

                  <Typography variant="body2" sx={{ color: 'text.secondary', mb: 1.5 }}>
                    {t('twoFactorSetup.stepScan')}
                  </Typography>
                  <Box sx={{ display: 'flex', justifyContent: 'center', mb: 3 }}>
                    <Box sx={{ border: '1px solid', borderColor: 'divider', lineHeight: 0 }}>
                      <WasmQrCode value={setupData.qr_code_url} size={160} marginSize={4} title={t('twoFactorSetup.qrCodeTitle')} />
                    </Box>
                  </Box>
                </>
              ) : (
                <>
                  <Typography variant="body1" sx={{ mb: 3 }}>
                    {t('twoFactorSetup.stepScan')}
                  </Typography>

                  <Box sx={{ display: 'flex', justifyContent: 'center', mb: 3 }}>
                    {/* Rendered locally: the otpauth URI contains the TOTP secret and must not be sent to a third-party QR service */}
                    <Box sx={{ border: '1px solid', borderColor: 'divider', lineHeight: 0 }}>
                      <WasmQrCode value={setupData.qr_code_url} size={200} marginSize={4} title={t('twoFactorSetup.qrCodeTitle')} />
                    </Box>
                  </Box>

                  <Typography variant="body1" sx={{ mb: 1 }}>
                    {t('twoFactorSetup.manualEntry')}
                  </Typography>
                  <Paper sx={{ p: 2, bgcolor: 'var(--hotel-surface-sunken)', mb: 3 }}>
                    <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
                      <Typography variant="body2" sx={{ fontFamily: 'monospace', flexGrow: 1, minWidth: 0, overflowWrap: 'anywhere' }}>
                        {setupData.secret}
                      </Typography>
                      <IconButton size="small" onClick={() => copyToClipboard(setupData.secret)} aria-label={t('twoFactorSetup.copySetupKey')}>
                        <CopyIcon fontSize="small" />
                      </IconButton>
                    </Box>
                  </Paper>
                </>
              )}

              <Typography variant="body1" sx={{ mb: 2 }}>
                {t('twoFactorSetup.stepVerify')}
              </Typography>
              <TextField
                fullWidth
                label={t('twoFactorSetup.verificationCodeLabel')}
                value={verificationCode}
                onChange={(e) => setVerificationCode(e.target.value.replace(/\D/g, '').slice(0, 6))}
                sx={{ mb: 1 }}
                slotProps={{
                  htmlInput: { maxLength: 6, inputMode: 'numeric', autoComplete: 'one-time-code' }
                }}
              />
              <Typography variant="body2" sx={{
                color: "text.secondary"
              }}>
                {t('twoFactorSetup.backupCodesAfterEnable')}
              </Typography>
            </Box>
          )}
        </DialogContent>
        <DialogActions>
          <Button onClick={closeSetup}>{t('common:actions.cancel')}</Button>
          <Button
            onClick={handleEnable2FA}
            variant="contained"
            disabled={verificationCode.length !== 6 || loading}
          >
            {t('twoFactorSetup.enableAction')}
          </Button>
        </DialogActions>
      </Dialog>
      {/* Backup Codes Dialog — shown exactly once, right after 2FA is enabled */}
      <Dialog open={enableBackupCodes.length > 0} maxWidth="sm" fullWidth fullScreen={fullScreen}>
        <DialogTitle>{t('twoFactorSetup.backupCodesDialogTitle')}</DialogTitle>
        <DialogContent>
          <Typography sx={{ mb: 2 }}>
            {t('twoFactorSetup.backupCodesDialogBody')}
          </Typography>
          <Paper
            sx={{
              p: 2,
              bgcolor: 'var(--hotel-warning-bg)',
              border: '1px solid var(--hotel-warning-border)',
            }}
          >
            <Typography variant="body2" sx={{ fontWeight: 600, mb: 1 }}>
              {t('twoFactorSetup.backupCodesWarning')}
            </Typography>
            <Grid container spacing={1}>
              {enableBackupCodes.map((code, index) => (
                <Grid key={index} size={6}>
                  <Typography variant="body2" sx={{ fontFamily: 'monospace', fontWeight: 500 }}>
                    {code}
                  </Typography>
                </Grid>
              ))}
            </Grid>
            <Box sx={{ display: 'flex', justifyContent: 'center', mt: 2 }}>
              <Button
                size="small"
                startIcon={<CopyIcon />}
                onClick={() => copyToClipboard(enableBackupCodes.join('\n'))}
              >
                {t('twoFactorSetup.copyAll')}
              </Button>
            </Box>
          </Paper>
        </DialogContent>
        <DialogActions>
          <Button variant="contained" onClick={() => setEnableBackupCodes([])}>
            {t('twoFactorSetup.codesSaved')}
          </Button>
        </DialogActions>
      </Dialog>
      {/* Disable 2FA Dialog */}
      <Dialog open={showDisableDialog} onClose={closeDisable} fullWidth fullScreen={fullScreen}>
        <DialogTitle>{t('twoFactorSetup.disableDialogTitle')}</DialogTitle>
        <DialogContent>
          <Typography sx={{ mb: 2 }}>
            {t('twoFactorSetup.disableConfirm')}
          </Typography>
          <TextField
            fullWidth
            type="password"
            autoComplete="current-password"
            label={t('security.currentPassword')}
            value={disablePassword}
            onChange={(e) => setDisablePassword(e.target.value)}
            autoFocus
            sx={{ mb: 2 }}
          />
          <TextField
            fullWidth
            label={t('twoFactorSetup.disableCodeLabel')}
            value={disableCode}
            // An authenticator code or a backup code: digits, hex letters and
            // hyphens only, uppercased the way the codes are printed.
            onChange={(e) =>
              setDisableCode(e.target.value.toUpperCase().replace(/[^0-9A-F-]/g, '').slice(0, BACKUP_CODE_LENGTH))
            }
            onKeyDown={(e) => {
              if (e.key === 'Enter' && disablePassword && disableCode.trim() && !loading) {
                e.preventDefault();
                void handleDisable2FA();
              }
            }}
            sx={{ mb: 1 }}
            slotProps={{
              htmlInput: {
                name: 'one-time-code',
                autoComplete: 'one-time-code',
                inputMode: 'text',
                autoCapitalize: 'characters',
                autoCorrect: 'off',
                spellCheck: false,
                maxLength: BACKUP_CODE_LENGTH,
                style: { fontSize: '16px', letterSpacing: '1px', fontVariantNumeric: 'tabular-nums' },
              },
            }}
          />
          <Typography variant="body2" sx={{
            color: "text.secondary"
          }}>
            {t('twoFactorSetup.disableUndoWarning')}
          </Typography>
        </DialogContent>
        <DialogActions>
          <Button onClick={closeDisable}>{t('common:actions.cancel')}</Button>
          <Button
            onClick={handleDisable2FA}
            variant="contained"
            color="error"
            disabled={!disablePassword || !disableCode.trim() || loading}
          >
            {t('twoFactorSetup.disableTitle')}
          </Button>
        </DialogActions>
      </Dialog>
      {/* Regenerate Backup Codes Dialog */}
      <Dialog open={showRegenerateDialog} onClose={closeRegenerate} maxWidth="sm" fullWidth fullScreen={fullScreen}>
        <DialogTitle>{t('twoFactorSetup.regenerateDialogTitle')}</DialogTitle>
        <DialogContent>
          <Typography sx={{ mb: 2 }}>
            {t('twoFactorSetup.regenerateConfirm')}
          </Typography>
          <TextField
            fullWidth
            autoFocus
            type="password"
            autoComplete="current-password"
            label={t('security.currentPassword')}
            value={regeneratePassword}
            onChange={(e) => setRegeneratePassword(e.target.value)}
            sx={{ mb: 2 }}
          />
          <TextField
            fullWidth
            label={t('twoFactorSetup.regenerateCodeLabel')}
            value={regenerateCode}
            // Regenerating takes an authenticator code only (a backup code
            // could be the last one), so this is the numeric keypad.
            onChange={(e) => setRegenerateCode(sanitizeTotpCode(e.target.value))}
            onKeyDown={(e) => {
              if (e.key === 'Enter' && regeneratePassword && isCompleteTotpCode(regenerateCode) && !loading) {
                e.preventDefault();
                void handleRegenerateCodes();
              }
            }}
            placeholder="000000"
            sx={{ mb: 2 }}
            slotProps={{
              htmlInput: {
                name: 'one-time-code',
                autoComplete: 'one-time-code',
                inputMode: 'numeric',
                pattern: '[0-9]*',
                maxLength: TOTP_CODE_LENGTH,
                style: { fontSize: '20px', letterSpacing: '6px', fontVariantNumeric: 'tabular-nums' },
              },
            }}
          />

          {newBackupCodes.length > 0 && (
            <Paper
              sx={{
                p: 2,
                mt: 2,
                bgcolor: 'var(--hotel-success-bg)',
                border: '1px solid var(--hotel-success-border)',
              }}
            >
              <Typography variant="body2" sx={{ fontWeight: 600, mb: 1 }}>
                {t('twoFactorSetup.newCodesReady')}
              </Typography>
              <Grid container spacing={1}>
                {newBackupCodes.map((code, index) => (
                  <Grid key={index} size={6}>
                    <Typography variant="body2" sx={{ fontFamily: 'monospace', fontWeight: 500 }}>
                      {code}
                    </Typography>
                  </Grid>
                ))}
              </Grid>
              <Box sx={{ display: 'flex', justifyContent: 'center', mt: 2 }}>
                <Button
                  size="small"
                  startIcon={<CopyIcon />}
                  onClick={() => copyToClipboard(newBackupCodes.join('\n'))}
                >
                  {t('twoFactorSetup.copyAll')}
                </Button>
              </Box>
            </Paper>
          )}
        </DialogContent>
        <DialogActions>
          <Button onClick={closeRegenerate}>{t('common:actions.cancel')}</Button>
          <Button
            onClick={handleRegenerateCodes}
            variant="contained"
            disabled={!regeneratePassword || !isCompleteTotpCode(regenerateCode) || loading}
          >
            {newBackupCodes.length > 0 ? t('common:actions.close') : t('twoFactorSetup.generateNewCodes')}
          </Button>
        </DialogActions>
      </Dialog>
    </Box>
  );
};

export default TwoFactorSetup;
