import React, { useEffect, useState } from 'react';
import ReservedCheckInDialog from '../../../../rooms/components/RoomManagement/components/ReservedCheckInDialog';
import type {
  BookingUpdateRequest,
  BookingWithDetails,
  CheckInAdvisory,
  CheckInRequest,
} from '../../../../../types';
import { BookingsService, GuestsService } from '../../../../../api';
import { isGuestBlacklistedError } from '../../../../../api/bookings.service';
import { useAuth } from '../../../../../auth/AuthContext';
import { useCheckInGuestMutation } from '../../../hooks/useBookingQueries';
import { useCurrency } from '../../../../../hooks/useCurrency';
import { getHotelSettings } from '../../../../../utils/hotelSettings';
import { isPositiveMoney, subtractMoney, sumMoney, toMoneyNumber } from '../../../../../utils/money';
import { emitApiNotification } from '../../../../../utils/apiNotifications';
import { getErrorMessage } from '../../../utils/bookingPageUtils';
import { useTranslation } from '../../../../../i18n';

interface CheckInDialogProps {
  open: boolean;
  booking: BookingWithDetails | null;
  onClose: () => void;
  onError: (message: string) => void;
  onCompleted: () => Promise<void> | void;
}

const CheckInDialog: React.FC<CheckInDialogProps> = ({ open, booking, onClose, onError, onCompleted }) => {
  const { t } = useTranslation('bookings');
  const { hasPermission } = useAuth();
  const canOverrideDnr = hasPermission('bookings:manage');
  const { format: formatCurrency, symbol: currencySymbol } = useCurrency();
  const checkInGuestMutation = useCheckInGuestMutation();
  const paymentMethods = getHotelSettings().payment_methods;

  const [processing, setProcessing] = useState(false);
  const [advisory, setAdvisory] = useState<CheckInAdvisory | null>(null);
  const [dnrOverrideReason, setDnrOverrideReason] = useState('');
  const [dnrBlockedMessage, setDnrBlockedMessage] = useState<string | null>(null);
  const [paymentChoice, setPaymentChoice] = useState<'pay_now' | 'pay_later'>('pay_later');
  const [paymentMethod, setPaymentMethod] = useState('Cash');
  const [amountPaid, setAmountPaid] = useState(0);
  const [depositChoice, setDepositChoice] = useState<'receive' | 'waive'>('receive');
  const [depositAmount, setDepositAmount] = useState(0);
  const [depositMethod, setDepositMethod] = useState('Cash');
  const [waiveReason, setWaiveReason] = useState('');
  // IC is collected at check-in (optional at booking creation); phone optional.
  const [icNumber, setIcNumber] = useState('');
  const [phone, setPhone] = useState('');

  // Re-seed the form when the dialog opens or its booking changes (adjusted
  // during render); the guest-profile back-fill below stays in an effect.
  const [seededFor, setSeededFor] = useState<{ open: boolean; booking: typeof booking } | null>(null);
  if (!seededFor || seededFor.open !== open || seededFor.booking !== booking) {
    setSeededFor({ open, booking });
    if (open && booking) {
      const totalAmt = toMoneyNumber(booking.total_amount);
      const remainingDue =
        booking.balance_due !== undefined && booking.balance_due !== null
          ? Math.max(0, toMoneyNumber(booking.balance_due))
          : Math.max(0, subtractMoney(totalAmt, toMoneyNumber(booking.total_paid)));
      const alreadyPaid = booking.payment_status === 'paid' || !isPositiveMoney(remainingDue);
      const isOnline = (booking.source || '').trim().toLowerCase() === 'online';
      const deskCharges = sumMoney([
        toMoneyNumber(booking.tourism_tax_amount),
        toMoneyNumber(booking.extra_bed_charge),
      ]);
      // Online channels settle the room charge separately; when collecting at
      // check-in on an online booking with desk charges (e.g. tourism tax),
      // default to Cash for the desk-charge share so tourism tax is never
      // rolled into the OTA payment.
      const defaultAmount = alreadyPaid
        ? 0
        : isOnline && isPositiveMoney(deskCharges)
          ? Math.min(remainingDue, deskCharges)
          : remainingDue;
      setPaymentChoice('pay_later');
      setPaymentMethod(
        isOnline && isPositiveMoney(deskCharges) ? 'Cash' : (booking.payment_method || 'Cash'),
      );
      setAmountPaid(defaultAmount);
      setDepositChoice('receive');
      setDepositAmount(getHotelSettings().deposit_amount);
      setDepositMethod('Cash');
      setWaiveReason('');
      setIcNumber('');
      setPhone(booking.guest_phone || '');
      setAdvisory(null);
      setDnrOverrideReason('');
      setDnrBlockedMessage(null);
    }
  }

  useEffect(() => {
    if (!open || !booking) return undefined;
    let cancelled = false;
    // Back-fill IC / phone from the guest profile (booking summary omits IC).
    if (booking.guest_id !== undefined && booking.guest_id !== null) {
      GuestsService.getGuest(booking.guest_id)
        .then((guest) => {
          if (cancelled) return;
          setIcNumber((current) => (current.trim() ? current : guest.ic_number || ''));
          setPhone((current) => (current.trim() ? current : guest.phone || ''));
        })
        .catch(() => { /* leave for manual entry */ });
    }
    if (typeof BookingsService?.getCheckInAdvisory === 'function') {
      BookingsService.getCheckInAdvisory(String(booking.id))
        .then((res) => {
          if (!cancelled) setAdvisory(res);
        })
        .catch(() => {
          if (!cancelled) setAdvisory(null);
        });
    }
    return () => {
      cancelled = true;
    };
  }, [open, booking]);

  const handleConfirm = async () => {
    if (!booking) return;
    if (!icNumber.trim()) {
      onError(t('checkIn.icRequiredError'));
      return;
    }
    if (depositChoice === 'receive' && !isPositiveMoney(depositAmount)) {
      onError(t('checkIn.depositRequiredError'));
      return;
    }
    try {
      setProcessing(true);
      // Single atomic request: deposit fields + payment + the status flip all go
      // through the check-in endpoint, which commits them in one transaction.
      // (Don't push payment_status — recording the payments row is what flips the
      // derived status; an override would be overwritten by the backend anyway.)
      const bookingUpdate: BookingUpdateRequest = {};
      const isOnlineBooking = (booking.source || '').trim().toLowerCase() === 'online';
      if (paymentChoice === 'pay_now' && !isOnlineBooking) {
        bookingUpdate.payment_method = paymentMethod;
      }
      if (depositChoice === 'receive') {
        bookingUpdate.deposit_paid = true;
        bookingUpdate.deposit_amount = toMoneyNumber(depositAmount);
        bookingUpdate.payment_note = `Deposit received (${depositMethod})`;
        bookingUpdate.deposit_payment_method = depositMethod;
      } else {
        bookingUpdate.deposit_paid = false;
        bookingUpdate.deposit_amount = 0;
        bookingUpdate.payment_note = `Deposit waived: ${waiveReason}`;
      }
      const checkinPayload: CheckInRequest = {
        booking_update: bookingUpdate,
        guest_update: {
          ic_number: icNumber.trim(),
          ...(phone.trim() ? { phone: phone.trim() } : {}),
        },
        ...(dnrOverrideReason.trim() ? { dnr_override_reason: dnrOverrideReason.trim() } : {}),
      };
      const isAlreadyPaid =
        booking.payment_status === 'paid' ||
        (booking.balance_due !== undefined && booking.balance_due !== null && !isPositiveMoney(booking.balance_due));
      if (!isAlreadyPaid && paymentChoice === 'pay_now' && isPositiveMoney(amountPaid)) {
        checkinPayload.payment_record = {
          amount: toMoneyNumber(amountPaid),
          payment_method: paymentMethod,
          payment_type: 'booking',
          notes: 'Payment collected at check-in',
        };
      }
      await checkInGuestMutation.mutateAsync({ bookingId: booking.id, data: checkinPayload });
      onClose();
      emitApiNotification({ severity: 'success', message: t('checkIn.success') });
      await onCompleted();
    } catch (err: unknown) {
      const dnr = isGuestBlacklistedError(err);
      if (dnr.isBlacklisted) {
        setDnrBlockedMessage(dnr.message);
        onError(dnr.message);
      } else {
        onError(getErrorMessage(err) || t('checkIn.failed'));
      }
    } finally {
      setProcessing(false);
    }
  };

  return (
    <ReservedCheckInDialog
      open={open}
      onClose={() => { if (!processing) onClose(); }}
      onCancel={onClose}
      booking={booking}
      formatCurrency={formatCurrency}
      currencySymbol={currencySymbol}
      paymentMethods={paymentMethods}
      paymentChoice={paymentChoice}
      onPaymentChoiceChange={setPaymentChoice}
      paymentMethod={paymentMethod}
      onPaymentMethodChange={setPaymentMethod}
      amountPaid={amountPaid}
      onAmountPaidChange={setAmountPaid}
      depositChoice={depositChoice}
      onDepositChoiceChange={setDepositChoice}
      depositMethod={depositMethod}
      onDepositMethodChange={setDepositMethod}
      depositAmount={depositAmount}
      onDepositAmountChange={setDepositAmount}
      waiveReason={waiveReason}
      onWaiveReasonChange={setWaiveReason}
      icNumber={icNumber}
      onIcNumberChange={setIcNumber}
      phone={phone}
      onPhoneChange={setPhone}
      processing={processing}
      onCheckIn={handleConfirm}
      vipStatus={advisory?.vip_status}
      isBlacklisted={Boolean(advisory?.is_blacklisted)}
      blacklistReason={advisory?.blacklist_reason}
      canOverrideDnr={canOverrideDnr}
      dnrOverrideReason={dnrOverrideReason}
      onDnrOverrideReasonChange={setDnrOverrideReason}
      dnrBlockedMessage={dnrBlockedMessage}
    />
  );
};

export default CheckInDialog;
