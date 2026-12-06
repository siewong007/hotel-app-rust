/**
 * Online pre-check-in wizard.
 *
 * Reached from the emailed booking link (`?token=` captured into
 * sessionStorage) or from the booking-number lookup at `/guest-checkin`.
 * Everything here runs on the booking access token — no account required —
 * until the guest chooses to create one, which is what unlocks the identity
 * step and, with it, checking in without queueing at the desk.
 *
 * Steps are addressed by id rather than index: the account step disappears once
 * a portal session exists, and an index-based stepper would silently shift the
 * guest onto the wrong panel at that moment.
 */
import React, { useCallback, useEffect, useMemo, useState } from 'react';
import { useNavigate, useSearchParams } from '../../../router';
import {
  Container,
  Paper,
  Typography,
  Button,
  Box,
  Alert,
  LinearProgress,
  Stack,
  Step,
  StepLabel,
  Stepper,
} from '@mui/material';
import { GuestPortalService } from '../../../api';
import {
  Booking,
  Guest,
  GuestEkycStatusSummary,
  GuestPortalAutoCheckinResponse,
} from '../../../types';
import { LogoLoader } from '../../../components';
import { GuestPaymentPanel } from '../../guest-portal/components/GuestPaymentPanel';
import { IdentitySection } from '../../guest-portal/components/dashboard/IdentitySection';
import { prepareOptionalReceiptImage } from '../../guest-portal/utils/lazyReceiptPrep';
import { guestErrorMessage } from '../../guest-portal/utils/feedback';
import { useTranslation } from '../../../i18n';
import { toApiError } from '../../../api/client';
import { formatStatusLabel } from '../../../utils/formatters';
import { formatHotelDate } from '../../../utils/date';
import { captureBookingAccessToken } from '../../guest-portal/api/bookingAccessTokenStore';
import { getValidPortalToken } from '../../guest-portal/api/portalTokenStore';
import { useAuth } from '../../../auth/AuthContext';
import { usePortalSessionBootstrap } from '../../guest-portal/hooks/usePortalSessionBootstrap';
import { ClaimAccountStep } from './guestCheckIn/ClaimAccountStep';
import { PreCheckInDetailsStep } from './guestCheckIn/PreCheckInDetailsStep';
import { useAutoFocusError } from '../../../hooks/useAutoFocusError';
import { useIsPhone } from '../../../hooks/useIsPhone';

function needsOnlinePayment(status: string | undefined): boolean {
  return status === 'pending' || status === 'pending_payment';
}

type StepId = 'payment' | 'details' | 'account' | 'identity' | 'done';

export const GuestCheckInForm: React.FC = () => {
  const { t, tOr } = useTranslation('guestPortal');
  const isPhone = useIsPhone();
  const navigate = useNavigate();
  const [searchParams, setSearchParams] = useSearchParams();
  const token = captureBookingAccessToken(searchParams);

  const [booking, setBooking] = useState<Booking | null>(null);
  const [guest, setGuest] = useState<Guest | null>(null);
  const [ekycSummary, setEkycSummary] = useState<GuestEkycStatusSummary | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [receiptRequestPaymentId, setReceiptRequestPaymentId] = useState<number | null>(null);
  const [receiptRequestMessage, setReceiptRequestMessage] = useState<string | null>(null);
  const [receiptAlreadyUploaded, setReceiptAlreadyUploaded] = useState(false);
  const [receiptFile, setReceiptFile] = useState<File | null>(null);
  const [receiptUploading, setReceiptUploading] = useState(false);
  const [receiptUploadError, setReceiptUploadError] = useState<string | null>(null);
  const [receiptSubmitted, setReceiptSubmitted] = useState(false);

  // Portal session minted in this visit (claim-account) or kept in this tab.
  // A guest already signed in to their account (password or Google) gets a
  // portal session from that login, so the wizard must not ask them to
  // register again just because this tab has no stored portal token.
  const { isAuthenticated, user } = useAuth();
  const isSignedInGuest = isAuthenticated && user?.user_type === 'guest';
  const [claimedPortalToken, setPortalTokenState] = useState<string | null>(() =>
    getValidPortalToken(user?.user_type === 'guest' ? user.id : undefined),
  );
  const portalBootstrap = usePortalSessionBootstrap();
  const portalToken = claimedPortalToken ?? (isSignedInGuest ? portalBootstrap.token : null);
  const [hasAccount, setHasAccount] = useState(false);
  const [activeStep, setActiveStep] = useState<StepId | null>(null);
  const [detailsSaved, setDetailsSaved] = useState(false);
  const [accountNotice, setAccountNotice] = useState<string | null>(null);
  const [checkinResult, setCheckinResult] = useState<GuestPortalAutoCheckinResponse | null>(null);
  const [checkinError, setCheckinError] = useState<string | null>(null);
  const [checkingIn, setCheckingIn] = useState(false);
  const receiptUploadErrorRef = useAutoFocusError(receiptUploadError);
  const checkinErrorRef = useAutoFocusError(checkinError);

  const applyBookingResponse = useCallback(
    (
      response: Awaited<ReturnType<typeof GuestPortalService.getBooking>>,
      options?: { keepStep?: boolean },
    ) => {
      setBooking(response.booking);
      setGuest(response.guest);
      setEkycSummary(response.ekyc_summary ?? null);
      setReceiptRequestPaymentId(response.receipt_request_payment_id ?? null);
      setReceiptRequestMessage(response.receipt_request_message ?? null);
      setReceiptAlreadyUploaded(Boolean(response.receipt_uploaded));
      setHasAccount(Boolean(response.has_account));

      if (!options?.keepStep) {
        // Start where the guest actually has something to do: money first
        // when it is outstanding, otherwise straight into their details.
        const paymentOutstanding =
          needsOnlinePayment(response.booking?.status) ||
          (Boolean(response.receipt_request_payment_id) && !response.receipt_uploaded);
        setActiveStep(paymentOutstanding ? 'payment' : 'details');
      }
    },
    [],
  );

  const loadBookingData = useCallback(
    async (options?: { keepStep?: boolean }) => {
      try {
        const response = await GuestPortalService.getBooking(token!);
        applyBookingResponse(response, options);
      } catch (err) {
        setError(guestErrorMessage(err, t('checkin.form.errors.loadFailed')));
      } finally {
        setLoading(false);
      }
    },
    [token, t, applyBookingResponse],
  );

  useEffect(() => {
    if (searchParams.has('token')) {
      const next = new URLSearchParams(searchParams);
      next.delete('token');
      setSearchParams(next, { replace: true });
    }
  }, [searchParams, setSearchParams]);

  // No token: show the error straight away (adjusted during render).
  const [tokenCheck, setTokenCheck] = useState<{ token: typeof token; t: typeof t } | null>(null);
  if (!tokenCheck || tokenCheck.token !== token || tokenCheck.t !== t) {
    setTokenCheck({ token, t });
    if (!token) {
      setError(t('checkin.form.errors.missingToken'));
      setLoading(false);
    }
  }

  useEffect(() => {
    if (!token) return;
    let active = true;
    void GuestPortalService.getBooking(token)
      .then((response) => {
        if (!active) return;
        applyBookingResponse(response);
      })
      .catch((err) => {
        if (!active) return;
        setError(guestErrorMessage(err, t('checkin.form.errors.loadFailed')));
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [token, t, applyBookingResponse]);

  const needsReceipt =
    Boolean(receiptRequestPaymentId) && !receiptAlreadyUploaded && !receiptSubmitted;
  const showPayment =
    Boolean(token && needsOnlinePayment(booking?.status)) &&
    !needsReceipt &&
    !receiptSubmitted &&
    !receiptAlreadyUploaded;
  const paymentStepRelevant = showPayment || needsReceipt || receiptSubmitted;

  const steps = useMemo(() => {
    const list: { id: StepId; label: string }[] = [];
    if (paymentStepRelevant) list.push({ id: 'payment', label: t('checkin.form.steps.payment') });
    list.push({ id: 'details', label: t('checkin.form.steps.details') });
    // Only offer "create account" to a guest who has none and is not signed in.
    if (!portalToken && !isSignedInGuest && !hasAccount) {
      list.push({ id: 'account', label: t('checkin.form.steps.account') });
    }
    list.push({ id: 'identity', label: t('checkin.form.steps.identity') });
    list.push({ id: 'done', label: t('checkin.form.steps.done') });
    return list;
  }, [paymentStepRelevant, portalToken, isSignedInGuest, hasAccount, t]);

  const stepIndex = steps.findIndex((step) => step.id === activeStep);

  /**
   * Move to a step. Arriving at the summary re-reads the booking, because
   * eligibility was last read on page load — before the guest had filed the
   * eKYC the verdict now depends on.
   */
  const goToStep = useCallback(
    (id: StepId) => {
      setActiveStep(id);
      if (id === 'done') void loadBookingData({ keepStep: true });
    },
    [loadBookingData],
  );

  /** The step after `from`, skipping any that no longer apply. */
  const advanceFrom = useCallback(
    (from: StepId) => {
      const index = steps.findIndex((step) => step.id === from);
      const next = index >= 0 ? steps[index + 1] : undefined;
      goToStep(next ? next.id : 'done');
    },
    [steps, goToStep],
  );

  const goBackFrom = useCallback(
    (from: StepId) => {
      const index = steps.findIndex((step) => step.id === from);
      if (index > 0) goToStep(steps[index - 1].id);
    },
    [steps, goToStep],
  );

  // The server sends both a stable `block_code` and English reason text; map
  // the code to a localized message and keep the server text as the fallback
  // for codes this build doesn't know yet.
  const blockReasonText = (summary: GuestEkycStatusSummary): string => {
    const reason = summary.auto_checkin_block_reason ?? '';
    const code = summary.auto_checkin_block_code;
    if (!code) return reason;
    return tOr(`checkin.block.${code}`, reason, {
      date: booking?.check_in_date ? formatHotelDate(booking.check_in_date) : '',
      status: booking?.status ? formatStatusLabel(booking.status) : '',
    });
  };

  const handleCheckIn = async () => {
    if (!token) return;
    setCheckingIn(true);
    setCheckinError(null);
    try {
      const result = await GuestPortalService.autoCheckin(token);
      setCheckinResult(result);
      setEkycSummary(result.ekyc_summary);
    } catch (err) {
      // The backend owns every gate, so a refusal here is authoritative and its
      // message is the reason. Re-read the booking so the panel below agrees
      // with it rather than still offering the button.
      const apiError = toApiError(err, t('checkin.form.errors.checkinFailed'));
      const blockCode =
        typeof apiError.details === 'object' && apiError.details !== null
          ? (apiError.details as { block_code?: unknown }).block_code
          : undefined;
      setCheckinError(
        typeof blockCode === 'string'
          ? tOr(`checkin.block.${blockCode}`, apiError.message, {
              date: booking?.check_in_date ? formatHotelDate(booking.check_in_date) : '',
              status: booking?.status ? formatStatusLabel(booking.status) : '',
            })
          : apiError.message,
      );
      void loadBookingData({ keepStep: true });
    } finally {
      setCheckingIn(false);
    }
  };

  const handleReceiptUpload = async () => {
    if (!token || !receiptRequestPaymentId || !receiptFile) return;
    setReceiptUploading(true);
    setReceiptUploadError(null);
    try {
      await GuestPortalService.uploadPaymentReceipt(token, receiptRequestPaymentId, receiptFile);
      setReceiptSubmitted(true);
      setReceiptFile(null);
    } catch (err) {
      setReceiptUploadError(guestErrorMessage(err, t('checkin.form.payment.uploadFailed')));
    } finally {
      setReceiptUploading(false);
    }
  };

  if (loading) {
    return (
      <Container maxWidth="sm" sx={{ mt: { xs: 3, sm: 8 } }}>
        <LogoLoader variant="page" label={t('checkin.form.loading')} />
      </Container>
    );
  }

  if (error && !booking) {
    return (
      <Container maxWidth="sm" sx={{ mt: { xs: 2, sm: 8 }, mb: 4 }}>
        <Paper elevation={3} sx={{ p: { xs: 2.5, sm: 4 } }}>
          <Alert severity="error" role="alert">{error}</Alert>
          <Button
            variant="outlined"
            fullWidth
            sx={{ mt: 3 }}
            onClick={() => navigate('/guest-checkin')}
          >
            {t('checkin.backToStart')}
          </Button>
        </Paper>
      </Container>
    );
  }

  const paymentHeading = needsReceipt
    ? t('checkin.form.payment.receiptTitle')
    : t('checkin.form.payment.payTitle');
  const paymentSubtitle = needsReceipt
    ? t('checkin.form.payment.receiptSubtitle')
    : showPayment
      ? t('checkin.form.payment.paySubtitle')
      : t('checkin.form.payment.notRequiredSubtitle');

  return (
    <Container maxWidth="md" sx={{ mt: { xs: 2, sm: 8 }, mb: 4 }}>
      <Paper elevation={3} sx={{ p: { xs: 2.5, sm: 4 } }}>
        <Box sx={{ textAlign: 'center', mb: 3 }}>
          <Typography variant="h4" component="h1" gutterBottom>
            {t('checkin.form.title')}
          </Typography>
          <Typography variant="body2" sx={{ color: 'text.secondary' }}>
            {t('checkin.form.subtitle')}
          </Typography>
        </Box>

        {steps.length > 1 && stepIndex >= 0 && (
          isPhone ? (
            <Box sx={{ mb: 3 }} data-testid="checkin-mobile-progress">
              <Typography variant="body2" sx={{ fontWeight: 700, mb: 1 }}>
                {stepIndex + 1}/{steps.length} · {steps[stepIndex].label}
              </Typography>
              <LinearProgress
                variant="determinate"
                value={((stepIndex + 1) / steps.length) * 100}
                sx={{ borderRadius: 999, height: 6 }}
              />
            </Box>
          ) : (
            <Stepper activeStep={stepIndex} alternativeLabel sx={{ mb: 4 }}>
              {steps.map((step) => (
                <Step key={step.id}>
                  <StepLabel>{step.label}</StepLabel>
                </Step>
              ))}
            </Stepper>
          )
        )}

        {error && (
          <Alert severity="error" role="alert" sx={{ mb: 3 }} onClose={() => setError(null)}>
            {error}
          </Alert>
        )}

        {(booking?.booking_number || guest?.nick_name) && (
          <Box sx={{ mb: 3 }}>
            {booking?.booking_number && (
              <Typography variant="body1">
                {t('checkin.form.bookingLabel')} <strong>{booking.booking_number}</strong>
              </Typography>
            )}
            {booking?.check_in_date && booking?.check_out_date && (
              <Typography variant="body2" sx={{ color: 'text.secondary' }}>
                {t('checkin.form.stayDates', {
                  checkIn: booking.check_in_date,
                  checkOut: booking.check_out_date,
                })}
              </Typography>
            )}
            {guest?.nick_name && (
              <Typography variant="body2" sx={{ color: 'text.secondary' }}>
                {guest.nick_name}
              </Typography>
            )}
          </Box>
        )}

        {activeStep === 'payment' && (
          <Box>
            <Typography variant="h6" component="h2" gutterBottom>
              {paymentHeading}
            </Typography>
            <Typography variant="body2" sx={{ color: 'text.secondary', mb: 2 }}>
              {paymentSubtitle}
            </Typography>

            {showPayment && (
              <Paper variant="outlined" sx={{ p: { xs: 2, sm: 3 }, mb: 3 }}>
                {/*
                  The pre-arrival token endpoint (`GET /guest-portal/booking`,
                  backed by GuestPortalBookingView) is a guest-safe subset that
                  does not include a total/amount field, so `amount` is
                  intentionally omitted rather than guessed; the backend derives
                  the charge from the booking and never accepts an amount from
                  the client.
                */}
                <GuestPaymentPanel
                  mode="token"
                  token={token!}
                  onPaid={() => {
                    void loadBookingData({ keepStep: true });
                    advanceFrom('payment');
                  }}
                />
              </Paper>
            )}

            {needsReceipt ? (
              <Box sx={{ mb: 3 }}>
                {receiptRequestMessage ? (
                  <Alert severity="error" role="alert" sx={{ mb: 2 }}>
                    {receiptRequestMessage}
                  </Alert>
                ) : null}
                <Typography variant="subtitle2" component="div" sx={{ mb: 0.5 }}>
                  {t('checkin.form.payment.uploadTitle')}
                </Typography>
                <Typography variant="body2" sx={{ color: 'text.secondary', mb: 1 }}>
                  {t('checkin.form.payment.uploadHint')}
                </Typography>
                <Stack
                  direction={{ xs: 'column', sm: 'row' }}
                  spacing={1}
                  sx={{ alignItems: { sm: 'center' } }}
                >
                  <Button component="label" variant="outlined" disabled={receiptUploading}>
                    {receiptFile ? receiptFile.name : t('checkin.form.payment.uploadChoose')}
                    <input
                      hidden
                      type="file"
                      accept="image/jpeg,image/png,image/webp,application/pdf"
                      aria-label={t('checkin.form.payment.uploadSelectAria')}
                      onChange={(event) => {
                        setReceiptUploadError(null);
                        prepareOptionalReceiptImage(event.target.files?.[0] ?? null, setReceiptFile);
                      }}
                    />
                  </Button>
                  <Button
                    variant="contained"
                    disabled={!receiptFile || receiptUploading}
                    onClick={() => void handleReceiptUpload()}
                  >
                    {receiptUploading
                      ? t('checkin.form.payment.uploading')
                      : t('checkin.form.payment.uploadButton')}
                  </Button>
                </Stack>
                {receiptUploadError ? (
                  <Alert severity="error" role="alert" ref={receiptUploadErrorRef} tabIndex={-1} sx={{ mt: 1 }}>
                    {receiptUploadError}
                  </Alert>
                ) : null}
              </Box>
            ) : null}

            {receiptSubmitted || receiptAlreadyUploaded ? (
              <Alert severity="success" role="alert" sx={{ mb: 3 }}>
                {t('checkin.form.payment.receiptSubmitted')}
              </Alert>
            ) : null}

            <Stack direction="row" spacing={1} sx={{ mt: 2 }}>
              <Box sx={{ flexGrow: 1 }} />
              <Button variant="contained" onClick={() => advanceFrom('payment')}>
                {t('checkin.continue')}
              </Button>
            </Stack>
          </Box>
        )}

        {activeStep === 'details' && (
          <PreCheckInDetailsStep
            token={token!}
            guest={guest}
            booking={booking}
            onSaved={(result) => {
              setBooking(result.booking);
              setGuest(result.guest);
              setDetailsSaved(true);
              advanceFrom('details');
            }}
            onSkip={() => advanceFrom('details')}
            onBack={paymentStepRelevant ? () => goBackFrom('details') : undefined}
          />
        )}

        {activeStep === 'account' && (
          <ClaimAccountStep
            token={token!}
            booking={booking}
            guest={guest}
            onClaimed={({ portalToken: newToken, emailVerificationRequired }) => {
              setPortalTokenState(newToken);
              setAccountNotice(
                emailVerificationRequired
                  ? t('checkin.form.accountReadyVerify')
                  : t('checkin.form.accountReady'),
              );
              goToStep('identity');
            }}
            onSkip={() => goToStep('done')}
            onBack={() => goBackFrom('account')}
          />
        )}

        {activeStep === 'identity' && (
          <Box>
            {accountNotice && (
              <Alert severity="success" role="alert" sx={{ mb: 2 }}>
                {accountNotice}
              </Alert>
            )}
            {portalToken ? (
              <>
                <IdentitySection token={portalToken} initialGuest={guest} />
                <Stack direction="row" spacing={1} sx={{ mt: 3 }}>
                  {steps.findIndex((step) => step.id === 'identity') > 0 && (
                    <Button variant="text" onClick={() => goBackFrom('identity')} sx={{ minHeight: 44 }}>
                      {t('common:actions.back')}
                    </Button>
                  )}
                  <Box sx={{ flexGrow: 1 }} />
                  <Button variant="contained" onClick={() => goToStep('done')} sx={{ minHeight: 44 }}>
                    {t('checkin.continue')}
                  </Button>
                </Stack>
              </>
            ) : (
              <Alert
                severity="info"
                role="alert"
                action={
                  hasAccount && !isSignedInGuest ? (
                    <Button color="inherit" size="small" onClick={() => navigate('/login')}>
                      {t('checkin.form.signIn')}
                    </Button>
                  ) : undefined
                }
              >
                {hasAccount && !isSignedInGuest
                  ? t('checkin.form.identityNeedsSignIn')
                  : t('checkin.form.identityNeedsAccount')}
              </Alert>
            )}
          </Box>
        )}

        {activeStep === 'done' && (
          <Box>
            <Typography variant="h6" component="h2" gutterBottom>
              {t('checkin.form.done.title')}
            </Typography>
            {/*
              One summary container for every fact the guest needs on the way
              out — account notice, saved details, the check-in verdict, and
              the identity status. Each fact stays its own line; they just no
              longer arrive as scattered standalone alerts.
            */}
            <Paper variant="outlined" sx={{ p: { xs: 2, sm: 3 }, mb: 3 }}>
              <Stack spacing={2}>
                {accountNotice && (
                  <Alert severity="success" role="alert">
                    {accountNotice}
                  </Alert>
                )}
                {detailsSaved && (
                  <Alert severity="success" role="alert">
                    {t('checkin.form.done.detailsSaved')}
                  </Alert>
                )}
                {checkinResult ? (
                  <Alert severity="success" role="alert">
                    <Typography variant="subtitle2" component="div">
                      {t('checkin.form.done.checkedIn', { room: checkinResult.room_number })}
                    </Typography>
                    <Typography variant="body2">{checkinResult.message}</Typography>
                  </Alert>
                ) : (
                  <>
                    {checkinError && (
                      <Alert severity="warning" role="alert" ref={checkinErrorRef} tabIndex={-1}>
                        {checkinError}
                      </Alert>
                    )}
                    {ekycSummary?.can_auto_checkin ? (
                      <>
                        <Alert severity="success" role="alert">
                          {t('checkin.form.done.eligible')}
                        </Alert>
                        <Button
                          variant="contained"
                          size="large"
                          fullWidth
                          disabled={checkingIn}
                          onClick={() => void handleCheckIn()}
                        >
                          {checkingIn
                            ? t('checkin.form.done.checkingIn')
                            : t('checkin.form.done.checkInNow')}
                        </Button>
                      </>
                    ) : ekycSummary?.auto_checkin_block_reason ? (
                      <Alert
                        severity="info"
                        role="alert"
                        action={
                          // Some reasons are the guest's to fix (a missing IC or
                          // passport); the rest are ours (a room still being
                          // cleaned, eKYC in review). Only offer the way back when
                          // going back would actually change the verdict.
                          ekycSummary.auto_checkin_block_code === 'identity_document_required' ? (
                            <Button
                              color="inherit"
                              size="small"
                              onClick={() => goToStep('details')}
                            >
                              {t('checkin.form.done.updateDetails')}
                            </Button>
                          ) : undefined
                        }
                      >
                        {blockReasonText(ekycSummary)}
                      </Alert>
                    ) : null}
                  </>
                )}
              </Stack>
            </Paper>
            <Typography variant="body2" sx={{ color: 'text.secondary', mb: 3 }}>
              {t('checkin.form.done.bringId')}
            </Typography>
            {!checkinResult && steps.findIndex((step) => step.id === 'done') > 0 && (
              <Button variant="text" onClick={() => goBackFrom('done')} sx={{ minHeight: 44, mb: 1 }}>
                {t('common:actions.back')}
              </Button>
            )}
          </Box>
        )}

        <Button
          variant="text"
          fullWidth
          sx={{ mt: 2, minHeight: 44 }}
          onClick={() => navigate('/guest-checkin')}
        >
          {t('checkin.backToStart')}
        </Button>
      </Paper>
    </Container>
  );
};

export default GuestCheckInForm;
