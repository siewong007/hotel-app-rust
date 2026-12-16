import React, { useEffect, useState } from 'react';
import {
  Alert,
  Box,
  Button,
  CircularProgress,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  TextField,
  Typography,
} from '@mui/material';
import { EditCalendar as EditCalendarIcon, Lock as LockIcon } from '@mui/icons-material';
import { InvoicesService, type PaymentVoidPreview } from '../../../api/invoices.service';
import { useCurrency } from '../../../hooks/useCurrency';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { useResetOnChange } from '../../../hooks/useResetOnChange';
import { useTranslation } from '../../../i18n';
import { formatHotelDate, formatLocalDate, toHotelDateString } from '../../../utils/date';
import { formatStatusLabel } from '../../../utils/formatters';
import { toMoneyNumber } from '../../../utils/money';
import type { CheckoutPaymentRecord } from '../types';
import { isValidStaffReason, MIN_STAFF_REASON_LENGTH } from '../utils/payments';

export interface AdjustPaymentDateDialogProps {
  open: boolean;
  payment: CheckoutPaymentRecord | null;
  onClose: () => void;
  onSuccess: (updatedPayment: CheckoutPaymentRecord) => void | Promise<void>;
}

const getInitialDate = (payment: CheckoutPaymentRecord | null): string => {
  if (!payment) return '';
  return toHotelDateString(payment.payment_date || payment.created_at || '') || formatLocalDate();
};

/**
 * Manager/Admin dialog to adjust a completed bill payment's business date.
 * Enforces mandatory audit notes and password (+ optional 2FA) re-verification,
 * and warns when the source or target business day is already closed by Night Audit.
 */
const AdjustPaymentDateDialog: React.FC<AdjustPaymentDateDialogProps> = ({
  open,
  payment,
  onClose,
  onSuccess,
}) => {
  const { t } = useTranslation('finance');
  const { format: formatCurrency } = useCurrency();
  const isPhone = useIsPhone();

  const [targetDate, setTargetDate] = useState('');
  const [notes, setNotes] = useState('');
  const [password, setPassword] = useState('');
  const [totpCode, setTotpCode] = useState('');
  const [preview, setPreview] = useState<PaymentVoidPreview | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const paymentId = payment?.id ?? null;
  const initialDate = payment ? getInitialDate(payment) : '';

  useResetOnChange([open, paymentId, initialDate], () => {
    if (!open || paymentId === null) {
      setTargetDate('');
      setNotes('');
      setPassword('');
      setTotpCode('');
      setPreview(null);
      setError(null);
      return;
    }
    setTargetDate(initialDate);
    setNotes('');
    setPassword('');
    setTotpCode('');
    setPreview(null);
    setError(null);
  });

  useEffect(() => {
    if (!open || paymentId === null) return;
    let cancelled = false;
    Promise.resolve(InvoicesService.getVoidPreview(paymentId))
      .then((res) => {
        if (!cancelled && res && res.payment_id === paymentId) {
          setPreview(res);
        }
      })
      .catch(() => undefined);

    return () => {
      cancelled = true;
    };
  }, [open, paymentId]);

  const currentDate =
    preview?.original_business_date ||
    (payment ? toHotelDateString(payment.payment_date || payment.created_at || '') : '');
  const today = toHotelDateString(new Date()) || formatLocalDate();

  const isFutureDate = Boolean(targetDate) && targetDate > today;
  const isSameDate = Boolean(targetDate) && Boolean(currentDate) && targetDate === currentDate;
  const notesValid = isValidStaffReason(notes);
  const showNotesTooShort = notes.length > 0 && !notesValid;
  const canSubmit =
    Boolean(payment) &&
    Boolean(targetDate) &&
    !isFutureDate &&
    !isSameDate &&
    notesValid &&
    password.length > 0 &&
    !submitting;

  const lastClosed = preview?.last_closed_audit_date ?? null;
  const fromClosed = Boolean(lastClosed && currentDate && currentDate <= lastClosed);
  const toClosed = Boolean(lastClosed && targetDate && !isFutureDate && targetDate <= lastClosed);

  const closedDayWarning = (() => {
    if (!fromClosed && !toClosed) return null;
    const fromLabel = formatHotelDate(currentDate);
    const toLabel = formatHotelDate(targetDate);
    if (fromClosed && toClosed && !isSameDate) {
      return t('checkout.adjustDate.closedWarningBoth', { fromDate: fromLabel, toDate: toLabel });
    }
    if (toClosed && !isSameDate) {
      return t('checkout.adjustDate.closedWarningTo', { toDate: toLabel });
    }
    if (fromClosed) {
      return t('checkout.adjustDate.closedWarningFrom', { fromDate: fromLabel });
    }
    return null;
  })();

  const handleClose = () => {
    if (submitting) return;
    onClose();
  };

  const handleSubmit = async () => {
    if (!payment || !canSubmit) return;
    setSubmitting(true);
    setError(null);
    try {
      const updated = await InvoicesService.adjustPaymentDate(payment.id, {
        payment_date: targetDate,
        notes,
        password,
        ...(totpCode.trim() ? { totp_code: totpCode.trim() } : {}),
      });
      await onSuccess(updated);
      onClose();
    } catch (err) {
      setError(
        err instanceof Error && err.message
          ? err.message
          : t('checkout.adjustDate.errorFallback'),
      );
    } finally {
      setSubmitting(false);
    }
  };

  const dateHelperText = isFutureDate
    ? t('checkout.adjustDate.futureDateError')
    : isSameDate
      ? t('checkout.adjustDate.sameDateError')
      : undefined;

  return (
    <Dialog
      open={open}
      onClose={handleClose}
      maxWidth="xs"
      fullWidth
      fullScreen={isPhone}
      aria-labelledby="adjust-payment-date-title"
    >
      <DialogTitle id="adjust-payment-date-title" sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
        <EditCalendarIcon fontSize="small" color="primary" />
        <span>{t('checkout.adjustDate.title')}</span>
      </DialogTitle>
      <DialogContent>
        <Typography variant="body2" sx={{ color: 'text.secondary', mb: 2 }}>
          {t('checkout.adjustDate.subtitle')}
        </Typography>

        {payment && (
          <Box
            sx={{
              p: 1.5,
              mb: 2,
              borderRadius: 1.5,
              bgcolor: 'var(--hotel-surface-sunken)',
              border: '1px solid var(--hotel-border-subtle)',
              display: 'flex',
              justifyContent: 'space-between',
              alignItems: 'center',
              gap: 1,
            }}
          >
            <Box>
              <Typography variant="body2" sx={{ fontWeight: 600 }}>
                {formatStatusLabel(payment.payment_method, '')}
              </Typography>
              <Typography variant="caption" sx={{ color: 'text.secondary' }}>
                {t('checkout.adjustDate.currentDate')}: {currentDate ? formatHotelDate(currentDate) : '—'}
              </Typography>
            </Box>
            <Typography variant="body2" sx={{ fontWeight: 700, color: 'var(--hotel-success)' }}>
              {formatCurrency(toMoneyNumber(payment.total_amount))}
            </Typography>
          </Box>
        )}

        {closedDayWarning && (
          <Alert
            severity="warning"
            role="alert"
            data-testid="adjust-date-closed-warning"
            sx={{ mb: 2, overflowWrap: 'anywhere' }}
          >
            {closedDayWarning}
          </Alert>
        )}

        {error && (
          <Alert severity="error" role="alert" sx={{ mb: 2, overflowWrap: 'anywhere' }}>
            {error}
          </Alert>
        )}

        <Box
          component="form"
          onSubmit={(e) => {
            e.preventDefault();
            if (canSubmit) void handleSubmit();
          }}
          sx={{ display: 'flex', flexDirection: 'column', gap: 2 }}
        >
          <TextField
            label={t('checkout.adjustDate.newDate')}
            type="date"
            size="small"
            fullWidth
            required
            value={targetDate}
            onChange={(e) => setTargetDate(e.target.value)}
            error={isFutureDate || isSameDate}
            helperText={dateHelperText}
            slotProps={{
              inputLabel: { shrink: true },
              htmlInput: { max: today, 'data-testid': 'adjust-date-input' },
            }}
          />

          <TextField
            label={t('checkout.adjustDate.notesLabel')}
            size="small"
            fullWidth
            required
            multiline
            minRows={2}
            value={notes}
            onChange={(e) => setNotes(e.target.value)}
            error={showNotesTooShort}
            helperText={
              showNotesTooShort
                ? t('reason.tooShort', { min: MIN_STAFF_REASON_LENGTH })
                : t('checkout.adjustDate.notesHelper')
            }
            slotProps={{
              htmlInput: { maxLength: 500, 'data-testid': 'adjust-date-notes' },
            }}
          />

          <TextField
            label={t('checkout.adjustDate.passwordLabel')}
            type="password"
            size="small"
            fullWidth
            required
            autoComplete="current-password"
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            slotProps={{
              htmlInput: { 'data-testid': 'adjust-date-password' },
            }}
          />

          <TextField
            label={t('checkout.adjustDate.totpLabel')}
            size="small"
            fullWidth
            autoComplete="one-time-code"
            value={totpCode}
            onChange={(e) => setTotpCode(e.target.value)}
            helperText={t('checkout.adjustDate.totpHelper')}
            slotProps={{
              htmlInput: {
                inputMode: 'numeric',
                pattern: '[0-9]*',
                maxLength: 8,
                'data-testid': 'adjust-date-totp',
              },
            }}
          />
        </Box>
      </DialogContent>
      <DialogActions>
        <Button onClick={handleClose} disabled={submitting}>
          {t('common:actions.cancel')}
        </Button>
        <Button
          variant="contained"
          color="warning"
          onClick={() => void handleSubmit()}
          disabled={!canSubmit}
          startIcon={submitting ? <CircularProgress size={16} color="inherit" /> : <LockIcon />}
        >
          {submitting ? t('checkout.adjustDate.submitting') : t('checkout.adjustDate.submit')}
        </Button>
      </DialogActions>
    </Dialog>
  );
};

export default AdjustPaymentDateDialog;
