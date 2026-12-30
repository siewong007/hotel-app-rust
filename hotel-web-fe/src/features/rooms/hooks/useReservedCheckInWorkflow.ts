import { useCallback, useContext, useState } from 'react';
import { BookingsService, GuestsService } from '../../../api';
import { isGuestBlacklistedError } from '../../../api/bookings.service';
import { AuthContext } from '../../../auth/AuthContext';
import type {
  BookingUpdateRequest,
  BookingWithDetails,
  CheckInAdvisory,
  CheckInRequest,
} from '../../../types';
import { getHotelSettings } from '../../../utils/hotelSettings';
import type { ApiNotificationSeverity } from '../../../utils/apiNotifications';
import { isPositiveMoney, subtractMoney, sumMoney, toMoneyNumber } from '../../../utils/money';
import { errorMessage } from '../../../utils/errorMessage';
import { useTranslation } from '../../../i18n/useTranslation';

type PaymentChoice = 'pay_now' | 'pay_later';
type DepositChoice = 'receive' | 'waive';

interface UseReservedCheckInWorkflowArgs {
  reload: () => Promise<void> | void;
  showSnackbar: (message: string, severity: ApiNotificationSeverity) => void;
}

export function useReservedCheckInWorkflow({
  reload,
  showSnackbar,
}: UseReservedCheckInWorkflowArgs) {
  const { t } = useTranslation('rooms');
  const auth = useContext(AuthContext);
  const canOverrideDnr = auth ? auth.hasPermission('bookings:manage') : false;
  const [dialogOpen, setDialogOpen] = useState(false);
  const [booking, setBooking] = useState<BookingWithDetails | null>(null);
  const [processing, setProcessing] = useState(false);
  const [paymentChoice, setPaymentChoice] = useState<PaymentChoice>('pay_later');
  const [paymentMethod, setPaymentMethod] = useState('Cash');
  const [amountPaid, setAmountPaid] = useState(0);
  const [depositChoice, setDepositChoice] = useState<DepositChoice>('receive');
  const [depositAmount, setDepositAmount] = useState(0);
  const [depositMethod, setDepositMethod] = useState('Cash');
  const [waiveReason, setWaiveReason] = useState('');
  // Identity document is required at check-in (it is optional at booking
  // creation); phone is optional. Pre-filled from the guest record on open so
  // guests who already have these on file don't need to re-enter them.
  const [icNumber, setIcNumber] = useState('');
  const [phone, setPhone] = useState('');
  const [advisory, setAdvisory] = useState<CheckInAdvisory | null>(null);
  const [dnrOverrideReason, setDnrOverrideReason] = useState('');
  const [dnrBlockedMessage, setDnrBlockedMessage] = useState<string | null>(null);

  const openWithBooking = useCallback((
    nextBooking: BookingWithDetails,
    fallbackPaymentMethod = 'Cash',
  ) => {
    const settingsDeposit = getHotelSettings().deposit_amount;
    const totalAmount = toMoneyNumber(nextBooking.total_amount);
    const remainingDue =
      nextBooking.balance_due !== undefined && nextBooking.balance_due !== null
        ? Math.max(0, toMoneyNumber(nextBooking.balance_due))
        : Math.max(0, subtractMoney(totalAmount, toMoneyNumber(nextBooking.total_paid)));
    const alreadyPaid = nextBooking.payment_status === 'paid' || !isPositiveMoney(remainingDue);
    const isOnline = (nextBooking.source || '').trim().toLowerCase() === 'online';
    const deskCharges = sumMoney([
      toMoneyNumber(nextBooking.tourism_tax_amount),
      toMoneyNumber(nextBooking.extra_bed_charge),
    ]);
    const defaultAmount = alreadyPaid
      ? 0
      : isOnline && isPositiveMoney(deskCharges)
        ? Math.min(remainingDue, deskCharges)
        : remainingDue;

    setBooking(nextBooking);
    setPaymentChoice('pay_later');
    setPaymentMethod(
      isOnline && isPositiveMoney(deskCharges)
        ? fallbackPaymentMethod
        : (nextBooking.payment_method || fallbackPaymentMethod),
    );
    setAmountPaid(defaultAmount);
    setDepositChoice('receive');
    setDepositAmount(settingsDeposit);
    setDepositMethod('Cash');
    setWaiveReason('');
    setIcNumber('');
    setPhone(nextBooking.guest_phone || '');
    setAdvisory(null);
    setDnrOverrideReason('');
    setDnrBlockedMessage(null);
    setDialogOpen(true);

    // Back-fill the identity document and phone from the guest profile (the
    // booking summary doesn't carry the IC). Best-effort: a failure just leaves
    // the fields for staff to complete manually.
    const guestId = nextBooking.guest_id;
    if (guestId !== undefined && guestId !== null) {
      GuestsService.getGuest(guestId)
        .then((guest) => {
          setIcNumber((current) => (current.trim() ? current : guest.ic_number || ''));
          setPhone((current) => (current.trim() ? current : guest.phone || ''));
        })
        .catch(() => {
          /* leave fields empty for manual entry */
        });
    }
    if (typeof BookingsService?.getCheckInAdvisory === 'function') {
      BookingsService.getCheckInAdvisory(String(nextBooking.id))
        .then((res) => setAdvisory(res))
        .catch(() => setAdvisory(null));
    }
  }, []);

  const close = useCallback(() => {
    if (processing) return;

    setDialogOpen(false);
    setBooking(null);
    setIcNumber('');
    setPhone('');
  }, [processing]);

  const cancel = useCallback(() => {
    setDialogOpen(false);
    setBooking(null);
    setIcNumber('');
    setPhone('');
  }, []);

  const checkIn = useCallback(async () => {
    if (!booking) {
      showSnackbar(t('notifications.noBookingSelected'), 'warning');
      return;
    }

    if (!icNumber.trim()) {
      showSnackbar(t('bookings:checkIn.icRequiredError'), 'warning');
      return;
    }

    if (depositChoice === 'receive' && !isPositiveMoney(depositAmount)) {
      showSnackbar(t('bookings:checkIn.depositRequiredError'), 'warning');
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

      await BookingsService.checkInGuest(String(booking.id), checkinPayload);

      showSnackbar(t('notifications.checkedInGuest', { guest: booking.guest_name, room: booking.room_number }), 'success');
      setDialogOpen(false);
      setBooking(null);
      setIcNumber('');
      setPhone('');
      await reload();
    } catch (error) {
      const dnr = isGuestBlacklistedError(error);
      if (dnr.isBlacklisted) {
        setDnrBlockedMessage(dnr.message);
        showSnackbar(dnr.message, 'error');
      } else {
        showSnackbar(errorMessage(error, t('errors.checkIn')), 'error');
      }
    } finally {
      setProcessing(false);
    }
  }, [
    amountPaid,
    booking,
    depositAmount,
    depositChoice,
    depositMethod,
    dnrOverrideReason,
    icNumber,
    paymentChoice,
    paymentMethod,
    phone,
    reload,
    showSnackbar,
    t,
    waiveReason,
  ]);

  return {
    dialogOpen,
    booking,
    processing,
    paymentChoice,
    setPaymentChoice,
    paymentMethod,
    setPaymentMethod,
    amountPaid,
    setAmountPaid,
    depositChoice,
    setDepositChoice,
    depositMethod,
    setDepositMethod,
    depositAmount,
    setDepositAmount,
    waiveReason,
    setWaiveReason,
    icNumber,
    setIcNumber,
    phone,
    setPhone,
    advisory,
    canOverrideDnr,
    dnrOverrideReason,
    setDnrOverrideReason,
    dnrBlockedMessage,
    openWithBooking,
    close,
    cancel,
    checkIn,
  };
}
