import CheckCircleOutlineIcon from '@mui/icons-material/CheckCircleOutlineOutlined';
import CloseIcon from '@mui/icons-material/Close';
import VerifiedOutlinedIcon from '@mui/icons-material/VerifiedOutlined';
import {
  Alert,
  Autocomplete,
  Box,
  Button,
  Chip,
  Divider,
  Drawer,
  IconButton,
  Paper,
  Stack,
  TextField,
  Typography,
} from '@mui/material';
import { useDeferredValue, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { BookingsService } from '../../../api/bookings.service';
import { getQueryErrorMessage, queryStaleTime } from '../../../api/queryConfig';
import { useResetOnChange } from '../../../hooks/useResetOnChange';
import { useTranslation } from '../../../i18n';
import type { BookingWithDetails } from '../../../types';
import { emitApiNotification } from '../../../utils/apiNotifications';
import { useRedeemBookingVoucher, useValidateVoucher } from '../hooks/usePromotionAdmin';
import type {
  RedeemBookingVoucherResponse,
  VoucherValidateResponse,
} from '../types';
import { formatCurrencyAmount, voucherKindLabel } from '../utils';

interface VoucherRedeemDrawerProps {
  open: boolean;
  onClose: () => void;
}

export function VoucherRedeemDrawer({ open, onClose }: VoucherRedeemDrawerProps) {
  const { t, tOr } = useTranslation('promotions');
  const validateMutation = useValidateVoucher();
  const redeemMutation = useRedeemBookingVoucher();

  const [code, setCode] = useState('');
  const [booking, setBooking] = useState<BookingWithDetails | null>(null);
  const [bookingSearch, setBookingSearch] = useState('');
  const [subtotal, setSubtotal] = useState('');
  const [amount, setAmount] = useState('');
  const [localError, setLocalError] = useState<string | null>(null);
  const [validationResult, setValidationResult] =
    useState<VoucherValidateResponse | null>(null);
  const [redemptionResult, setRedemptionResult] =
    useState<RedeemBookingVoucherResponse | null>(null);

  const deferredSearch = useDeferredValue(bookingSearch.trim());
  const bookingsQuery = useQuery({
    queryKey: ['promotions', 'admin', 'bookingLookup', deferredSearch],
    queryFn: () =>
      BookingsService.getBookingsPage({
        search: deferredSearch || undefined,
        page: 1,
        page_size: 10,
      }),
    enabled: open,
    staleTime: queryStaleTime.short,
  });

  useResetOnChange([open], () => {
    if (open) {
      setCode('');
      setBooking(null);
      setBookingSearch('');
      setSubtotal('');
      setAmount('');
      setLocalError(null);
      setValidationResult(null);
      setRedemptionResult(null);
      validateMutation.reset();
      redeemMutation.reset();
    }
  });

  const handleValidate = async () => {
    const trimmedCode = code.trim();
    if (!trimmedCode) {
      setLocalError(t('redeem.errors.codeRequired'));
      return;
    }
    setLocalError(null);
    setRedemptionResult(null);
    const parsedSubtotal = subtotal.trim() ? Number(subtotal) : null;
    const bookingIdNum = booking ? Number(booking.id) : null;
    const response = await validateMutation.mutateAsync({
      code: trimmedCode,
      booking_id:
        bookingIdNum != null && Number.isInteger(bookingIdNum) && bookingIdNum > 0
          ? bookingIdNum
          : null,
      subtotal:
        parsedSubtotal != null && Number.isFinite(parsedSubtotal)
          ? parsedSubtotal
          : null,
    });
    setValidationResult(response);
  };

  const handleRedeem = async () => {
    const trimmedCode = code.trim();
    if (!trimmedCode) {
      setLocalError(t('redeem.errors.codeRequired'));
      return;
    }
    const bookingIdNum = booking ? Number(booking.id) : null;
    if (bookingIdNum == null || !Number.isInteger(bookingIdNum) || bookingIdNum <= 0) {
      setLocalError(t('redeem.errors.bookingRequired'));
      return;
    }
    const parsedAmount = amount.trim() ? Number(amount) : null;
    if (
      parsedAmount != null &&
      (!Number.isFinite(parsedAmount) || parsedAmount <= 0)
    ) {
      setLocalError(t('redeem.errors.amountPositive'));
      return;
    }

    setLocalError(null);
    const response = await redeemMutation.mutateAsync({
      code: trimmedCode,
      booking_id: bookingIdNum,
      amount: parsedAmount,
    });
    setRedemptionResult(response);
    emitApiNotification({
      message: t('notify.voucherRedeemed', { booking: response.booking_number }),
      severity: 'success',
    });
  };

  const bookingOptions = bookingsQuery.data?.data ?? [];

  return (
    <Drawer
      anchor="right"
      open={open}
      onClose={onClose}
      slotProps={{ paper: { sx: { width: { xs: '100%', sm: 460 } } } }}
    >
      <Stack
        direction="row"
        sx={{
          alignItems: 'center',
          justifyContent: 'space-between',
          px: 2.5,
          py: 1.75,
        }}
      >
        <Box sx={{ minWidth: 0 }}>
          <Typography variant="h6" sx={{ fontWeight: 700 }} noWrap>
            {t('redeem.title')}
          </Typography>
          <Typography variant="caption" sx={{ color: 'text.secondary' }} noWrap>
            {t('redeem.subtitle')}
          </Typography>
        </Box>
        <IconButton onClick={onClose} aria-label={t('redeem.close')}>
          <CloseIcon />
        </IconButton>
      </Stack>
      <Divider />
      <Box sx={{ px: 2.5, pt: 2, pb: 'calc(16px + var(--sab, 0px))', overflowY: 'auto' }}>
        <Stack spacing={2}>
          <TextField
            label={t('redeem.codeLabel')}
            value={code}
            onChange={(e) => setCode(e.target.value)}
            helperText={t('redeem.codeHelp')}
            required
            fullWidth
          />

          <Autocomplete
            value={booking}
            options={bookingOptions}
            loading={bookingsQuery.isFetching}
            getOptionLabel={(option) =>
              `${option.booking_number} · ${option.guest_name}`
            }
            isOptionEqualToValue={(a, b) => a.id === b.id}
            filterOptions={(options) => options}
            onChange={(_e, value) => setBooking(value)}
            onInputChange={(_e, value) => setBookingSearch(value)}
            renderInput={(params) => (
              <TextField
                {...params}
                label={t('redeem.bookingLabel')}
                helperText={t('redeem.bookingHelp')}
              />
            )}
            renderOption={(props, option) => (
              <Box component="li" {...props} key={option.id}>
                <Box>
                  <Typography variant="body2" sx={{ fontWeight: 600 }}>
                    {option.booking_number} · {option.guest_name}
                  </Typography>
                  <Typography variant="caption" color="text.secondary">
                    {option.check_in_date} → {option.check_out_date}
                  </Typography>
                </Box>
              </Box>
            )}
          />

          <Stack direction={{ xs: 'column', sm: 'row' }} spacing={1.5}>
            <TextField
              size="small"
              type="number"
              label={t('redeem.subtotalOptional')}
              value={subtotal}
              onChange={(e) => setSubtotal(e.target.value)}
              slotProps={{ htmlInput: { min: 0, step: 0.01 } }}
              fullWidth
            />
            <TextField
              size="small"
              type="number"
              label={t('redeem.amountOptional')}
              value={amount}
              onChange={(e) => setAmount(e.target.value)}
              helperText={t('redeem.amountHelp')}
              slotProps={{ htmlInput: { min: 0.01, step: 0.01 } }}
              fullWidth
            />
          </Stack>

          <Stack direction="row" spacing={1}>
            <Button
              variant="outlined"
              startIcon={<VerifiedOutlinedIcon />}
              disabled={validateMutation.isPending}
              onClick={() => void handleValidate()}
              fullWidth
            >
              {validateMutation.isPending
                ? t('redeem.validating')
                : t('redeem.validateAction')}
            </Button>
            <Button
              variant="contained"
              startIcon={<CheckCircleOutlineIcon />}
              disabled={redeemMutation.isPending || !booking}
              onClick={() => void handleRedeem()}
              fullWidth
            >
              {redeemMutation.isPending
                ? t('redeem.redeeming')
                : t('redeem.redeemAction')}
            </Button>
          </Stack>

          {localError ? <Alert severity="error">{localError}</Alert> : null}
          {validateMutation.error ? (
            <Alert severity="error">
              {getQueryErrorMessage(validateMutation.error, t('redeem.validateError'))}
            </Alert>
          ) : null}
          {redeemMutation.error ? (
            <Alert severity="error">
              {getQueryErrorMessage(redeemMutation.error, t('redeem.redeemError'))}
            </Alert>
          ) : null}

          {validationResult ? (
            <Paper variant="outlined" sx={{ p: 1.75, bgcolor: 'var(--hotel-surface-sunken)' }}>
              <Stack spacing={1.25}>
                <Stack direction="row" sx={{ justifyContent: 'space-between', alignItems: 'center' }}>
                  <Box>
                    <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
                      {validationResult.promotion_name}
                    </Typography>
                    <Typography variant="caption" color="text.secondary">
                      {voucherKindLabel(validationResult.voucher_kind, tOr)} ·{' '}
                      {validationResult.code_masked}
                    </Typography>
                  </Box>
                  <Chip
                    size="small"
                    color={validationResult.valid ? 'success' : 'error'}
                    label={
                      validationResult.valid
                        ? t('redeem.validBadge')
                        : t('redeem.invalidBadge')
                    }
                  />
                </Stack>
                {validationResult.ineligible_reasons.length > 0 ? (
                  <Alert severity="warning" variant="outlined">
                    {validationResult.ineligible_reasons.join(' · ')}
                  </Alert>
                ) : null}
                <Stack direction="row" spacing={2} sx={{ flexWrap: 'wrap' }}>
                  {validationResult.estimated_discount != null ? (
                    <Box>
                      <Typography variant="caption" color="text.secondary">
                        {t('redeem.estimatedDiscount')}
                      </Typography>
                      <Typography variant="body2" sx={{ fontWeight: 700, color: 'success.main' }}>
                        -{formatCurrencyAmount(validationResult.estimated_discount, validationResult.currency)}
                      </Typography>
                    </Box>
                  ) : null}
                  {validationResult.net_total != null ? (
                    <Box>
                      <Typography variant="caption" color="text.secondary">
                        {t('redeem.netTotal')}
                      </Typography>
                      <Typography variant="body2" sx={{ fontWeight: 700 }}>
                        {formatCurrencyAmount(validationResult.net_total, validationResult.currency)}
                      </Typography>
                    </Box>
                  ) : null}
                  {validationResult.remaining_balance != null ? (
                    <Box>
                      <Typography variant="caption" color="text.secondary">
                        {t('vouchers.fieldBalance')}
                      </Typography>
                      <Typography variant="body2" sx={{ fontWeight: 700 }}>
                        {formatCurrencyAmount(validationResult.remaining_balance, validationResult.currency)}
                        {validationResult.balance_after != null
                          ? ` → ${formatCurrencyAmount(validationResult.balance_after, validationResult.currency)}`
                          : ''}
                      </Typography>
                    </Box>
                  ) : null}
                </Stack>
              </Stack>
            </Paper>
          ) : null}

          {redemptionResult ? (
            <Alert severity="success">
              <Typography variant="body2" sx={{ fontWeight: 700 }}>
                {t('redeem.successHeading', {
                  booking: redemptionResult.booking_number,
                })}
              </Typography>
              <Typography variant="caption" sx={{ display: 'block' }}>
                {t('redeem.successSummary', {
                  discount: formatCurrencyAmount(
                    redemptionResult.discount_amount,
                    redemptionResult.voucher.currency || 'USD',
                  ),
                  total: formatCurrencyAmount(
                    redemptionResult.booking_total_amount,
                    redemptionResult.voucher.currency || 'USD',
                  ),
                })}
              </Typography>
              {redemptionResult.promotion_auto_paused ? (
                <Typography variant="caption" sx={{ display: 'block', mt: 0.5 }}>
                  {t('redeem.autoPausedNotice')}
                </Typography>
              ) : null}
            </Alert>
          ) : null}
        </Stack>
      </Box>
    </Drawer>
  );
}
