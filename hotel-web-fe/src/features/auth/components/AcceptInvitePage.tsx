import React, { useEffect, useState } from 'react';
import {
  Alert,
  Box,
  Button,
  CircularProgress,
  Container,
  IconButton,
  InputAdornment,
  Paper,
  Stack,
  TextField,
  Typography,
} from '@mui/material';
import {
  CheckCircle as CheckCircleIcon,
  LockReset as InviteIcon,
  Visibility as VisibilityIcon,
  VisibilityOff as VisibilityOffIcon,
} from '@mui/icons-material';
import { AuthService } from '../../../api';
import { useNavigate, useSearchParams } from '../../../router';
import { useTranslation } from '../../../i18n';
import { errorMessage } from '../../../utils/errorMessage';

const AcceptInvitePage: React.FC = () => {
  const [searchParams, setSearchParams] = useSearchParams();
  const navigate = useNavigate();
  const { t } = useTranslation('auth');
  const [token] = useState<string | null>(() => searchParams.get('token'));
  const [password, setPassword] = useState('');
  const [confirmPassword, setConfirmPassword] = useState('');
  const [showPassword, setShowPassword] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [accepted, setAccepted] = useState(false);

  useEffect(() => {
    if (searchParams.has('token')) {
      const next = new URLSearchParams(searchParams);
      next.delete('token');
      setSearchParams(next, { replace: true });
    }
  }, [searchParams, setSearchParams]);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!token) {
      setError(t('acceptInvite.noToken'));
      return;
    }
    if (password.length < 8) {
      setError(t('validation.passwordTooShort'));
      return;
    }
    if (password !== confirmPassword) {
      setError(t('validation.passwordMismatch'));
      return;
    }

    setSubmitting(true);
    setError(null);
    try {
      await AuthService.acceptInvite(token, password);
      setAccepted(true);
    } catch (err) {
      setError(errorMessage(err, t('acceptInvite.failedFallback')));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <Box className="auth-page" sx={{ px: { xs: 1, sm: 2 } }}>
      <Container maxWidth="sm" className="auth-container" sx={{ position: 'relative', zIndex: 1 }}>
        <Paper
          className="auth-card"
          elevation={24}
          sx={{
            p: { xs: 2.5, sm: 5 },
            width: '100%',
          }}
        >
          <Box sx={{ textAlign: 'center', mb: 3 }}>
            <Box
              sx={{
                display: 'inline-flex',
                p: 2,
                borderRadius: 2,
                background: 'var(--hotel-primary-subtle)',
                border: '1px solid var(--hotel-primary-border)',
                mb: 2,
              }}
            >
              <InviteIcon sx={{ fontSize: 44, color: 'var(--hotel-primary)' }} />
            </Box>
            <Typography variant="h4" component="h1" gutterBottom sx={{ fontWeight: 700 }}>
              {t('acceptInvite.title')}
            </Typography>
            <Typography variant="body2" sx={{ color: 'text.secondary' }}>
              {t('acceptInvite.subtitle')}
            </Typography>
          </Box>

          {accepted ? (
            <Box sx={{ textAlign: 'center', py: 2 }}>
              <CheckCircleIcon sx={{ fontSize: 56, color: 'success.main', mb: 2 }} />
              <Typography variant="h6" gutterBottom sx={{ color: 'success.main' }}>
                {t('acceptInvite.successTitle')}
              </Typography>
              <Typography variant="body2" sx={{ color: 'text.secondary', mb: 3 }}>
                {t('acceptInvite.successBody')}
              </Typography>
              <Button
                variant="contained"
                fullWidth
                onClick={() => navigate('/login', { replace: true })}
              >
                {t('acceptInvite.goToLogin')}
              </Button>
            </Box>
          ) : !token ? (
            <Box sx={{ textAlign: 'center', py: 2 }}>
              <Alert severity="error" sx={{ mb: 3 }}>
                {t('acceptInvite.noToken')}
              </Alert>
              <Button
                variant="contained"
                onClick={() => navigate('/login', { replace: true })}
              >
                {t('acceptInvite.goToLogin')}
              </Button>
            </Box>
          ) : (
            <Box component="form" onSubmit={handleSubmit}>
              {error && (
                <Alert severity="error" sx={{ mb: 2 }}>
                  {error}
                </Alert>
              )}
              <Stack spacing={2.5}>
                <TextField
                  label={t('acceptInvite.passwordLabel')}
                  type={showPassword ? 'text' : 'password'}
                  value={password}
                  onChange={(e) => setPassword(e.target.value)}
                  required
                  fullWidth
                  autoComplete="new-password"
                  slotProps={{
                    input: {
                      endAdornment: (
                        <InputAdornment position="end">
                          <IconButton
                            onClick={() => setShowPassword((prev) => !prev)}
                            edge="end"
                            aria-label={showPassword ? t('login.hidePassword') : t('login.showPassword')}
                          >
                            {showPassword ? <VisibilityOffIcon /> : <VisibilityIcon />}
                          </IconButton>
                        </InputAdornment>
                      ),
                    },
                  }}
                />
                <TextField
                  label={t('acceptInvite.confirmPasswordLabel')}
                  type={showPassword ? 'text' : 'password'}
                  value={confirmPassword}
                  onChange={(e) => setConfirmPassword(e.target.value)}
                  required
                  fullWidth
                  autoComplete="new-password"
                />
                <Button
                  type="submit"
                  variant="contained"
                  size="large"
                  fullWidth
                  disabled={submitting}
                  startIcon={submitting ? <CircularProgress size={20} /> : null}
                >
                  {submitting ? t('acceptInvite.submitting') : t('acceptInvite.submit')}
                </Button>
              </Stack>
            </Box>
          )}
        </Paper>
      </Container>
    </Box>
  );
};

export default AcceptInvitePage;
