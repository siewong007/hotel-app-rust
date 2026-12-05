import React, { useEffect, useState } from 'react';
import { useNavigate, useSearchParams } from '../../../router';
import {
  Box,
  Container,
  Paper,
  TextField,
  Button,
  Typography,
  Alert,
  Grid,
  Fade,
  Collapse,
  CircularProgress,
  IconButton,
  InputAdornment,
} from '@mui/material';
import {
  ArrowBack as ArrowBackIcon,
  PersonAdd as RegisterIcon,
  Visibility as VisibilityIcon,
  VisibilityOff as VisibilityOffIcon,
} from '@mui/icons-material';
import { useAuth } from '../../../auth/AuthContext';
import { validateEmailKey, validatePhoneKey } from '../../../utils/validation';
import { guestErrorMessage } from '../../guest-portal/utils/feedback';
import { returnFromAuthPage, safeGuestRedirect } from '../guestRedirect';
import { LanguageSwitcher } from '../../../components/common/LanguageSwitcher';
import { useTranslation } from '../../../i18n';
import { useTurnstile } from '../turnstile/useTurnstile';
import { turnstileErrorMessage } from '../turnstile/turnstileError';
import { useAutoFocusError } from '../../../hooks/useAutoFocusError';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { ConsentNotice } from '../../legal/components/ConsentNotice';
import { REGISTRATION_NOTICE } from '../../legal/content';
import { buildNoticeConsentPayload } from '../../legal/noticeConsent';
import { useLegalLocale } from '../../legal/LegalLocaleContext';

const GUEST_LOGIN_REDIRECT_SECONDS = 5;

const RegisterPage: React.FC = () => {
  const isPhone = useIsPhone();
  const [formData, setFormData] = useState({
    username: '',
    email: '',
    password: '',
    confirmPassword: '',
    firstName: '',
    lastName: '',
    phone: '',
    addressLine1: '',
  });
  const [error, setError] = useState('');
  const [success, setSuccess] = useState('');
  const [showPassword, setShowPassword] = useState(false);
  const [showConfirmPassword, setShowConfirmPassword] = useState(false);
  const [loading, setLoading] = useState(false);
  const [redirectCountdown, setRedirectCountdown] = useState<number | null>(null);
  const [emailError, setEmailError] = useState('');
  const [phoneError, setPhoneError] = useState('');
  const { register } = useAuth();
  const navigate = useNavigate();
  const [searchParams] = useSearchParams();
  const { locale: legalLocale } = useLegalLocale();
  const { t } = useTranslation('auth');
  const { setContainer: setTurnstileContainer, ...turnstile } = useTurnstile('register');
  // See LoginPage: hold the button while the inline widget is still verifying.
  const awaitingTurnstile = turnstile.enabled && !turnstile.token && !turnstile.error;
  const errorRef = useAutoFocusError(error);

  useEffect(() => {
    if (redirectCountdown === null) {
      return;
    }

    if (redirectCountdown === 0) {
      // Carry the booking intent through to sign-in. Dropping it here is what
      // made "Book stay" -> register -> login end on the dashboard with the
      // booking abandoned.
      const redirectParam = safeGuestRedirect(searchParams.get('redirect'));
      navigate(
        redirectParam
          ? `/login?redirect=${encodeURIComponent(redirectParam)}`
          : '/login',
        { replace: true }
      );
      return;
    }

    const timer = window.setTimeout(() => {
      setRedirectCountdown(current => current === null ? null : current - 1);
    }, 1000);

    return () => window.clearTimeout(timer);
  }, [navigate, redirectCountdown, searchParams]);

  const handleBack = () => returnFromAuthPage(navigate, searchParams.get('redirect'));

  const handleInputChange = (e: React.ChangeEvent<HTMLInputElement>) => {
    const { name, value } = e.target;
    setFormData(prev => ({
      ...prev,
      [name]: value,
    }));

    // Clear field-specific errors
    if (name === 'email') {
      setEmailError('');
    } else if (name === 'phone') {
      setPhoneError('');
    }
  };

  const handleBlur = (field: string) => {
    if (field === 'email') {
      const key = formData.email.trim() ? validateEmailKey(formData.email) : '';
      setEmailError(key ? t(key) : '');
    } else if (field === 'phone') {
      const key = validatePhoneKey(formData.phone);
      setPhoneError(key ? t(key) : '');
    }
  };

  const validateForm = () => {
    if (!formData.username || !formData.firstName || !formData.lastName || !formData.phone || !formData.password || !formData.confirmPassword) {
      return t('validation.requiredFields');
    }

    if (formData.email.trim()) {
      const emailKey = validateEmailKey(formData.email);
      if (emailKey) {
        const message = t(emailKey);
        setEmailError(message);
        return message;
      }
    }

    const phoneKey = validatePhoneKey(formData.phone);
    if (phoneKey) {
      const message = t(phoneKey);
      setPhoneError(message);
      return message;
    }

    if (formData.password !== formData.confirmPassword) {
      return t('validation.passwordMismatch');
    }

    if (formData.password.length < 8) {
      return t('validation.passwordTooShort');
    }

    return null;
  };

  const handleRegister = async (e: React.FormEvent) => {
    e.preventDefault();
    setError('');
    setSuccess('');
    setRedirectCountdown(null);

    const validationError = validateForm();
    if (validationError) {
      setError(validationError);
      return;
    }

    // The inline widget below the submit button normally solves while the form
    // is being filled in; a missing token means it failed or is not finished.
    if (turnstile.enabled && !turnstile.token) {
      setError(
        turnstile.error
          ? turnstileErrorMessage(new Error(turnstile.error), t)
          : t('turnstile.incomplete')
      );
      return;
    }

    setLoading(true);

    try {
      // The notice under the submit button is the consent: pressing the button
      // is the act it governs, so the payload is built from the notice rather
      // than from ticked boxes. Nothing here can be submitted without the
      // sentence having been on screen.
      const consentPayload = buildNoticeConsentPayload(REGISTRATION_NOTICE, legalLocale);
      await register({
        username: formData.username,
        email: formData.email.trim() || undefined,
        password: formData.password,
        first_name: formData.firstName,
        last_name: formData.lastName,
        phone: formData.phone,
        address_line1: formData.addressLine1.trim() || undefined,
        consents: consentPayload.consents,
        marketing_opt_in: consentPayload.marketing_opt_in,
      }, turnstile.token);
      // Single-use: re-solve so a resubmit cannot replay a spent token.
      turnstile.reset();

      const requiresEmailVerification = Boolean(formData.email.trim());
      setSuccess(requiresEmailVerification
        ? t('register.successVerifyEmail')
        : t('register.success'));

      if (!requiresEmailVerification) {
        setRedirectCountdown(GUEST_LOGIN_REDIRECT_SECONDS);
      }
    } catch (err) {
      turnstile.reset();
      setError(guestErrorMessage(err, t('register.failed')));
    } finally {
      setLoading(false);
    }
  };

  return (
    <Box className="auth-page auth-page--register">
      <Container className="auth-container" maxWidth="sm" sx={{ position: 'relative', zIndex: 1 }}>
        <Fade in timeout={800}>
          <Paper
            className="auth-card"
            sx={{ p: { xs: 4, sm: 6 }, width: '100%', display: 'flex', flexDirection: 'column' }}
          >
            <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', mb: 2 }}>
              <Button
                startIcon={<ArrowBackIcon />}
                onClick={handleBack}
                sx={{ ml: -1, color: 'var(--hotel-text-secondary)' }}
              >
                {t('common.back')}
              </Button>
              {/* In the card's header row, not the page corner — see
                  LoginPage: page-absolute placement straddles the card edge
                  once the card fills a phone screen. */}
              <LanguageSwitcher color="default" size="small" />
            </Box>
            {/* Header - Modern Bold Typography */}
            <Box className="auth-heading" sx={{ mb: { xs: 3, sm: 4 } }}>
              <Typography variant="h1" sx={{ fontSize: { xs: '2.75rem', sm: '3.5rem' } }}>
                {t('register.title')}
              </Typography>
              <Typography
                variant="body2"
                sx={{ mt: 1, color: 'var(--hotel-text-secondary)' }}
              >
                {t('register.subtitle')}
              </Typography>
            </Box>

            {/* Error Alert */}
            <Collapse in={!!error}>
              <Alert severity="error" role="alert" ref={errorRef} tabIndex={-1} sx={{ mb: 2 }} onClose={() => setError('')}>
                {error}
              </Alert>
            </Collapse>

            {/* Success Alert */}
            <Collapse in={!!success}>
              <Alert
                severity="success"
                role="alert"
                sx={{
                  mb: 2,
                  alignItems: 'center',
                  '& .MuiAlert-message': { width: '100%' },
                }}
              >
                <Box sx={{ display: 'flex', alignItems: 'center', gap: 2 }}>
                  <Box sx={{ flex: 1 }}>
                    <Typography variant="body2" sx={{
                      fontWeight: 600
                    }}>
                      {success}
                    </Typography>
                    {redirectCountdown !== null && (
                      <Typography variant="caption" sx={{ display: 'block', mt: 0.5 }}>
                        {t('register.redirecting', { count: redirectCountdown })}
                      </Typography>
                    )}
                    <Button
                      size="small"
                      variant="outlined"
                      color="success"
                      onClick={() => navigate('/login', { replace: true })}
                      sx={{ mt: 1, textTransform: 'none' }}
                    >
                      {t('verifyEmail.goToLogin')}
                    </Button>
                  </Box>
                  {redirectCountdown !== null && (
                    <Box sx={{ position: 'relative', display: 'inline-flex', flexShrink: 0 }}>
                      <CircularProgress
                        variant="determinate"
                        value={((GUEST_LOGIN_REDIRECT_SECONDS - redirectCountdown) / GUEST_LOGIN_REDIRECT_SECONDS) * 100}
                        size={48}
                        thickness={4}
                        sx={{
                          color: 'success.main',
                          '& .MuiCircularProgress-circle': {
                            transition: 'stroke-dashoffset 1s linear',
                          },
                        }}
                      />
                      <Box
                        sx={{
                          position: 'absolute',
                          inset: 0,
                          display: 'flex',
                          alignItems: 'center',
                          justifyContent: 'center',
                        }}
                      >
                        <Typography
                          variant="caption"
                          sx={{
                            fontWeight: 700,
                            color: "success.main"
                          }}>
                          {redirectCountdown}
                        </Typography>
                      </Box>
                    </Box>
                  )}
                </Box>
              </Alert>
            </Collapse>

          <form onSubmit={handleRegister}>
            <Grid container spacing={2}>
              <Grid size={12}>
                <TextField
                  fullWidth
                  label={t('register.usernameLabel')}
                  name="username"
                  value={formData.username}
                  onChange={handleInputChange}
                  required
                  autoFocus={!isPhone}
                />
              </Grid>

              <Grid size={12}>
                <TextField
                  fullWidth
                  label={t('register.emailLabel')}
                  name="email"
                  type="email"
                  value={formData.email}
                  onChange={handleInputChange}
                  onBlur={() => handleBlur('email')}
                  error={!!emailError}
                  helperText={emailError}
                />
              </Grid>

              <Grid size={{ xs: 12, sm: 6 }}>
                <TextField
                  fullWidth
                  label={t('register.firstNameLabel')}
                  name="firstName"
                  value={formData.firstName}
                  onChange={handleInputChange}
                  required
                />
              </Grid>

              <Grid size={{ xs: 12, sm: 6 }}>
                <TextField
                  fullWidth
                  label={t('register.lastNameLabel')}
                  name="lastName"
                  value={formData.lastName}
                  onChange={handleInputChange}
                  required
                />
              </Grid>

              <Grid size={12}>
                <TextField
                  fullWidth
                  type="tel"
                  label={t('register.phoneLabel')}
                  name="phone"
                  value={formData.phone}
                  onChange={handleInputChange}
                  onBlur={() => handleBlur('phone')}
                  error={!!phoneError}
                  helperText={phoneError}
                  required
                />
              </Grid>

              <Grid size={12}>
                <TextField
                  fullWidth
                  label={t('register.addressLabel')}
                  name="addressLine1"
                  value={formData.addressLine1}
                  onChange={handleInputChange}
                  multiline
                  minRows={2}
                  slotProps={{
                    htmlInput: { maxLength: 255 }
                  }}
                />
              </Grid>

              <Grid size={12}>
                <TextField
                  fullWidth
                  label={t('register.passwordLabel')}
                  name="password"
                  type={showPassword ? 'text' : 'password'}
                  value={formData.password}
                  onChange={handleInputChange}
                  required
                  slotProps={{
                    input: {
                      endAdornment: (
                        <InputAdornment position="end">
                          <IconButton
                            aria-label={showPassword ? t('login.hidePassword') : t('login.showPassword')}
                            onClick={() => setShowPassword((prev) => !prev)}
                            onMouseDown={(e) => e.preventDefault()}
                            edge="end"
                            size="small"
                          >
                            {showPassword ? <VisibilityOffIcon /> : <VisibilityIcon />}
                          </IconButton>
                        </InputAdornment>
                      ),
                    },
                  }}
                />
              </Grid>

              <Grid size={12}>
                <TextField
                  fullWidth
                  label={t('register.confirmPasswordLabel')}
                  name="confirmPassword"
                  type={showConfirmPassword ? 'text' : 'password'}
                  value={formData.confirmPassword}
                  onChange={handleInputChange}
                  required
                  slotProps={{
                    input: {
                      endAdornment: (
                        <InputAdornment position="end">
                          <IconButton
                            aria-label={showConfirmPassword ? t('login.hidePassword') : t('login.showPassword')}
                            onClick={() => setShowConfirmPassword((prev) => !prev)}
                            onMouseDown={(e) => e.preventDefault()}
                            edge="end"
                            size="small"
                          >
                            {showConfirmPassword ? <VisibilityOffIcon /> : <VisibilityIcon />}
                          </IconButton>
                        </InputAdornment>
                      ),
                    },
                  }}
                />
              </Grid>
            </Grid>

            <ConsentNotice notice={REGISTRATION_NOTICE} />

            <Button
              type="submit"
              fullWidth
              variant="contained"
              sx={{ mt: 3, mb: 2, py: 1.5 }}
              disabled={loading || awaitingTurnstile || redirectCountdown !== null}
            >
              {loading ? <CircularProgress size={20} color="inherit" /> : t('register.submit')}
            </Button>

            {turnstile.enabled && (
              <Box
                ref={setTurnstileContainer}
                sx={{ display: 'flex', justifyContent: 'center', mb: 2, minHeight: 65 }}
              />
            )}
          </form>

          <Box sx={{ mt: 3, textAlign: 'center' }}>
            <Typography variant="body2" sx={{ color: 'var(--hotel-text-secondary)' }}>
              {t('register.alreadyHaveAccount')}{' '}
              <Button
                variant="text"
                sx={{
                  p: 0,
                  minWidth: 'auto',
                  fontSize: 'inherit',
                  textTransform: 'none',
                  fontWeight: 600,
                  color: 'var(--hotel-primary)',
                  '&:hover': {
                    background: 'transparent',
                    textDecoration: 'underline',
                    color: 'var(--hotel-primary-text)',
                  },
                }}
                onClick={() => navigate('/login')}
              >
                {t('register.signIn')}
              </Button>
            </Typography>
          </Box>
        </Paper>
        </Fade>
      </Container>
    </Box>
  );
};

export default RegisterPage;
