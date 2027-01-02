import React, { useEffect, useState, useRef } from 'react';
import { useNavigate, useSearchParams } from '../../../router';
import {
  Box,
  Container,
  Paper,
  Typography,
  Alert,
  Button,
  Stack,
  TextField,
} from '@mui/material';
import { CheckCircle as CheckCircleIcon, Error as ErrorIcon, Email as EmailIcon } from '@mui/icons-material';
import { AuthService } from '../../../api';
import { LogoLoader } from '../../../components';
import { guestErrorMessage } from '../../guest-portal/utils/feedback';
import { useTranslation } from '../../../i18n';

const EmailVerificationPage: React.FC = () => {
  const [searchParams, setSearchParams] = useSearchParams();
  const navigate = useNavigate();
  const { t } = useTranslation('auth');
  const [status, setStatus] = useState<'loading' | 'success' | 'error'>('loading');
  const [message, setMessage] = useState('');
  const [countdown, setCountdown] = useState(5);
  const [resendEmail, setResendEmail] = useState('');
  const [resending, setResending] = useState(false);
  const [resendFeedback, setResendFeedback] = useState<{ severity: 'success' | 'error'; text: string } | null>(null);
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const isMountedRef = useRef(true);
  const [token] = useState<string | null>(() => searchParams.get('token'));

  useEffect(() => {
    if (searchParams.has('token')) {
      const next = new URLSearchParams(searchParams);
      next.delete('token');
      setSearchParams(next, { replace: true });
    }
  }, [searchParams, setSearchParams]);

  useEffect(() => {
    isMountedRef.current = true;

    if (!token) {
      setStatus('error');
      setMessage(t('verifyEmail.noToken'));
      return;
    }

    const verifyEmail = async () => {
      try {
        await AuthService.verifyEmail(token);
        if (!isMountedRef.current) return;

        setStatus('success');
        setMessage(t('verifyEmail.success'));

        // Auto redirect after 5 seconds
        timerRef.current = setInterval(() => {
          if (!isMountedRef.current) return;
          setCountdown((prev) => {
            if (prev <= 1) {
              if (timerRef.current) clearInterval(timerRef.current);
              navigate('/login', { replace: true });
              return 0;
            }
            return prev - 1;
          });
        }, 1000);
      } catch (error) {
        if (!isMountedRef.current) return;
        setStatus('error');
        setMessage(guestErrorMessage(error, t('verifyEmail.failedFallback')));
      }
    };

    verifyEmail();

    return () => {
      isMountedRef.current = false;
      if (timerRef.current) {
        clearInterval(timerRef.current);
      }
    };
  }, [token, navigate, t]);

  const handleLoginRedirect = () => {
    navigate('/login', { replace: true });
  };

  const handleResendVerification = async (e: React.FormEvent) => {
    e.preventDefault();
    const email = resendEmail.trim();
    if (!email || !/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email)) {
      setResendFeedback({ severity: 'error', text: t('validation.emailInvalid') });
      return;
    }
    setResending(true);
    setResendFeedback(null);
    try {
      await AuthService.resendVerification(email);
      setResendFeedback({ severity: 'success', text: t('login.resendVerificationSuccess') });
    } catch (err) {
      setResendFeedback({
        severity: 'error',
        text: guestErrorMessage(err, t('login.resendVerificationFailed')),
      });
    } finally {
      setResending(false);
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
            textAlign: 'center',
          }}
        >
          <Box sx={{ mb: 4 }}>
            <Box sx={{
              display: 'inline-flex',
              p: 2,
              borderRadius: 2,
              background: 'var(--hotel-primary-subtle)',
              border: '1px solid var(--hotel-primary-border)',
              mb: 2,
            }}>
              <EmailIcon sx={{ fontSize: 48, color: 'var(--hotel-primary)' }} />
            </Box>
            <Typography variant="h4" component="h1" gutterBottom sx={{ fontWeight: 700, color: 'text.primary' }}>
              {t('verifyEmail.title')}
            </Typography>
          </Box>

          {status === 'loading' && (
            <Box sx={{ py: 4 }}>
              <LogoLoader variant="inline" size={48} sx={{ mb: 2 }} />
              <Typography variant="h6" gutterBottom>
                {t('verifyEmail.verifying')}
              </Typography>
              <Typography variant="body2" sx={{
                color: "text.secondary"
              }}>
                {t('verifyEmail.verifyingSubtitle')}
              </Typography>
            </Box>
          )}

          {status === 'success' && (
            <Box sx={{ py: 4 }}>
              <CheckCircleIcon sx={{ fontSize: 60, color: 'success.main', mb: 2 }} />
              <Typography variant="h6" gutterBottom sx={{ color: 'success.main' }}>
                {message}
              </Typography>
              <Typography
                variant="body2"
                sx={{
                  color: "text.secondary",
                  mb: 3
                }}>
                {t('verifyEmail.successNext')}
              </Typography>
              <Alert severity="info" role="alert" sx={{ mb: 3 }}>
                {t('verifyEmail.redirecting', { count: countdown })}
              </Alert>
              <Button
                variant="contained"
                onClick={handleLoginRedirect}
                sx={{ fontWeight: 600 }}
              >
                {t('verifyEmail.goToLogin')}
              </Button>
            </Box>
          )}

          {status === 'error' && (
            <Box sx={{ py: 4 }}>
              <ErrorIcon sx={{ fontSize: 60, color: 'error.main', mb: 2 }} />
              <Typography variant="h6" gutterBottom sx={{ color: 'error.main' }}>
                {t('verifyEmail.failedTitle')}
              </Typography>
              <Typography
                variant="body2"
                sx={{
                  color: "text.secondary",
                  mb: 3
                }}>
                {message}
              </Typography>
              <Alert severity="warning" role="alert" sx={{ mb: 3 }}>
                {t('verifyEmail.failedHint')}
              </Alert>
              <Box component="form" onSubmit={handleResendVerification} sx={{ mb: 3, textAlign: 'left' }}>
                <Stack spacing={1.5}>
                  <TextField
                    size="small"
                    type="email"
                    label={t('login.resendEmailLabel')}
                    value={resendEmail}
                    onChange={(e) => setResendEmail(e.target.value)}
                    fullWidth
                  />
                  <Button
                    type="submit"
                    variant="outlined"
                    disabled={resending}
                    fullWidth
                  >
                    {resending ? t('login.resendingVerification') : t('login.resendVerification')}
                  </Button>
                  {resendFeedback && (
                    <Alert severity={resendFeedback.severity} role="alert">
                      {resendFeedback.text}
                    </Alert>
                  )}
                </Stack>
              </Box>
              <Button
                variant="contained"
                onClick={handleLoginRedirect}
                sx={{ fontWeight: 600 }}
              >
                {t('verifyEmail.backToLogin')}
              </Button>
            </Box>
          )}
        </Paper>
      </Container>
    </Box>
  );
};

export default EmailVerificationPage;
