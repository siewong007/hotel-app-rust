import React, { useState, useEffect, useRef } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import {
  Dialog,
  DialogTitle,
  DialogContent,
  DialogActions,
  Button,
  Box,
  Typography,
  Grid,
  Divider,
  Paper,
  Chip,
  Alert,
  CircularProgress,
  TextField,
  InputAdornment,
  Select,
  MenuItem,
  FormControl,
  InputLabel,
  Collapse,
} from '@mui/material';
import {
  Receipt as ReceiptIcon,
  CheckCircle as CheckIcon,
  Print as PrintIcon,

  Business as BusinessIcon,
  Payment as PaymentIcon,
  Add as AddIcon,
  Close as CloseIcon,
  Edit as EditIcon,
  EditCalendar as EditCalendarIcon,
  Delete as DeleteIcon,
  Block as VoidIcon,
  PictureAsPdf as PictureAsPdfIcon,
} from '@mui/icons-material';
import { BookingWithDetails, CustomerLedger } from '../../../types';
import { useCurrency } from '../../../hooks/useCurrency';
import { BookingsService } from '../../../api';
import { toApiError } from '../../../api/client';
import { InvoicesService, type PaymentVoidPreview } from '../../../api/invoices.service';
import { LedgerService } from '../../../api/ledger.service';
import { queryKeys } from '../../../api/queryKeys';
import { useCheckoutInvoiceData } from '../hooks/useCheckoutInvoiceData';
import { useDepositResolution } from '../hooks/useDepositResolution';
import { calculateChargesFromInputs, emptyCharges, ChargesBreakdown } from '../utils/chargesCalculation';
import { downloadCheckoutFolioPdf } from '../utils/folioPdf';
import { isDepositLikePayment, isValidStaffReason, settledPaymentsTotal } from '../utils/payments';
import type { CheckoutPaymentRecord } from '../types';
import CheckoutInvoicePrintView from './CheckoutInvoicePrintView';
import GroupReceiptButton from './GroupReceiptButton';
import DepositSection, { DEPOSIT_STATUS_CHIP } from './DepositSection';
import {
  getSettlementLock,
  hasChannelPayout,
  initialRoomMethod,
  isRoomMethodAllowed,
  isSettlementLocked,
  paymentMethodsMatch,
} from '../../bookings/utils/settlementLock';
import { fetchBookingGroup, payBookingGroup } from '../../bookings/api';
import { defaultGroupPayMethod, getGroupPayMethods } from '../../bookings/utils/groupPayMethods';
import RoomPaymentMethodSelect, { getRoomMethodContext } from '../../bookings/components/payment/RoomPaymentMethodSelect';
import ReasonDialog from './ReasonDialog';
import AdjustPaymentDateDialog from './AdjustPaymentDateDialog';
import type { DepositForfeitInput, DepositRefundInput } from './DepositSection';
import { formatHotelDate, formatHotelDateTime, formatLocalDate, parseLocalDate, addLocalDays, toHotelDateString } from '../../../utils/date';
import { compareMoney, divideMoney, isGreaterMoney, isPositiveMoney, subtractMoney, sumMoney, toMoneyNumber } from '../../../utils/money';
import { escapeHtml } from '../../admin/components/CustomerLedger/customerLedgerPrint';
import { formatStatusLabel } from '../../../utils/formatters';
import { getIdempotencyAttempt, type IdempotencyAttempt } from '../../../utils/idempotency';
import { useConfirm } from '../../../components/common/ConfirmProvider';
import { useTranslation, statusLabel } from '../../../i18n';
import CollapsibleSection, { type CollapsibleSectionProps } from '../../../components/common/CollapsibleSection';
import PaperIsland from '../../../components/common/PaperIsland';
import { paperTokens } from '../../../theme';
import StatusChip from '../../../components/common/StatusChip';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { useAuth } from '../../../auth/AuthContext';
import BookingFolioServicesSection from '../../bookings/components/Bookings/BookingFolioServicesSection';
import { useErpWasmReady } from '../../../hooks/useErpWasmReady';
import { preloadPricingWasm } from '../../../wasm/pricingClient';

interface CheckoutInvoiceModalProps {
  open: boolean;
  onClose: () => void;
  booking: BookingWithDetails | null;
  onConfirmCheckout?: (lateCheckoutData?: { penalty: number; notes: string }, paymentMethod?: string) => Promise<void>;
  readOnly?: boolean;
  /**
   * When viewing a company city-ledger invoice, the customer ledger whose
   * payments back this booking. Payments and balance are then sourced from the
   * ledger (`customer_ledger_payments`) instead of the booking payments table,
   * and the inline record/edit/delete payment controls are hidden — company
   * payments are managed on the ledger itself.
   */
  ledger?: CustomerLedger | null;
  /**
   * Called after a city-ledger payment is recorded/edited/deleted from this
   * modal, so the parent (e.g. the Customer Ledger page) can refresh its
   * balances/collection totals.
   */
  onLedgerPaymentsChanged?: () => void;
}

const normalizeLedgerPaymentText = (value: string): string | undefined => {
  const normalized = value.trim();
  return normalized || undefined;
};

const getPaymentTimestamp = (payment: CheckoutPaymentRecord): string => (
  payment.payment_date || payment.created_at || ''
);

// Payment timestamps are instants (timestamptz); derive their calendar date /
// wall time in the hotel timezone so every viewer sees the same business date.
const formatPaymentDateForInput = (payment: CheckoutPaymentRecord): string =>
  toHotelDateString(getPaymentTimestamp(payment)) || formatLocalDate();

const formatPaymentDateTime = (payment: CheckoutPaymentRecord): string =>
  formatHotelDateTime(getPaymentTimestamp(payment));

/**
 * Phone-only collapsible wrapper for the step-1 money sections. On a phone
 * the section renders behind a CollapsibleSection header; on larger
 * viewports the children render unchanged so this shared modal keeps its
 * desktop invoice layout exactly. All wrapped inputs are controlled from
 * modal-level state, so the collapse's unmountOnExit drops no user input.
 */
const PhoneCollapsibleSection: React.FC<CollapsibleSectionProps & { isPhone: boolean }> = ({
  isPhone,
  children,
  ...sectionProps
}) => (isPhone ? <CollapsibleSection {...sectionProps}>{children}</CollapsibleSection> : <>{children}</>);

const CheckoutInvoiceModal: React.FC<CheckoutInvoiceModalProps> = ({
  open,
  onClose,
  booking: initialBooking,
  onConfirmCheckout,
  readOnly = false,
  ledger = null,
  onLedgerPaymentsChanged,
}) => {
  const { t, tOr } = useTranslation('finance');
  const { format: formatCurrency, symbol: currencySymbol } = useCurrency();
  const queryClient = useQueryClient();
  const confirm = useConfirm();
  const isPhone = useIsPhone();
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [checkoutStep, setCheckoutStep] = useState<'preview' | 'confirm'>('preview');

  // Company city-ledger receipt: payments come from the ledger and are managed
  // there, so the inline record/edit/delete controls are hidden here.
  const isLedgerView = Boolean(ledger);
  const liveBookingQuery = useQuery({
    queryKey: queryKeys.bookings.detail(initialBooking?.id ?? ''),
    queryFn: async () => {
      if (typeof BookingsService.getBookingById !== 'function') return null;
      return (await BookingsService.getBookingById(String(initialBooking!.id))) ?? null;
    },
    enabled:
      open
      && Boolean(initialBooking?.id)
      && !isLedgerView
      && typeof BookingsService.getBookingById === 'function',
    retry: false,
  });
  const booking = React.useMemo(
    () => (
      initialBooking && liveBookingQuery.data && String(liveBookingQuery.data.id) === String(initialBooking.id)
        ? { ...initialBooking, ...liveBookingQuery.data }
        : initialBooking
    ),
    [initialBooking, liveBookingQuery.data],
  );

  const {
    hotelSettings,
    roomPrice,
    guestCompanyName,
    guestAddress,
    guestPhone,
    guestIcNumber,
    payments,
    paymentsLoaded,
    paymentsLoadError,
    setPayments,
    depositRefunded,
    setDepositRefunded,
    editableDailyRates,
    setEditableDailyRates,
    reloadPayments,
  } = useCheckoutInvoiceData(booking, open, ledger);
  const paymentMethodsRef = useRef(hotelSettings.payment_methods);
  const latestBookingRef = useRef(booking);
  const activeBookingIdRef = useRef<string | null>(null);
  useEffect(() => {
    paymentMethodsRef.current = hotelSettings.payment_methods;
    latestBookingRef.current = booking;
    activeBookingIdRef.current = open && booking ? String(booking.id) : null;
  }, [hotelSettings.payment_methods, open, booking]);

  const { hasPermission } = useAuth();

  const invalidateInvoiceStateFor = async (targetBookingId: string | number) => {
    await Promise.all([
      queryClient.invalidateQueries({ queryKey: queryKeys.invoices.preview(targetBookingId) }),
      queryClient.invalidateQueries({ queryKey: queryKeys.invoices.payments(targetBookingId) }),
      queryClient.invalidateQueries({ queryKey: queryKeys.bookings.detail(targetBookingId) }),
      queryClient.invalidateQueries({ queryKey: queryKeys.bookings.paymentWorkflow(targetBookingId) }),
      queryClient.invalidateQueries({ queryKey: queryKeys.bookings.all }),
      queryClient.invalidateQueries({ queryKey: ['booking-groups'] }),
    ]);
  };

  const invalidateInvoiceState = async () => {
    if (!booking) return;
    await invalidateInvoiceStateFor(booking.id);
  };

  // Payment recording state
  const [showPaymentForm, setShowPaymentForm] = useState(false);
  const [paymentAmount, setPaymentAmount] = useState<number>(0);
  const [paymentMethod, setPaymentMethod] = useState('Cash');
  const [paymentReference, setPaymentReference] = useState('');
  const [paymentNotes, setPaymentNotes] = useState('');
  const [paymentDate, setPaymentDate] = useState(formatLocalDate());
  const [recordingPayment, setRecordingPayment] = useState(false);
  const [currentRoomPaidMethod, setCurrentRoomPaidMethod] = useState<string | null>(null);
  const paymentAttemptRef = useRef<IdempotencyAttempt | null>(null);
  const bookingIdForReset = booking?.id ?? null;
  useEffect(() => {
    setCurrentRoomPaidMethod(null);
    setRecordingPayment(false);
  }, [open, bookingIdForReset]);

  // Payment editing state
  const [editingPayment, setEditingPayment] = useState<CheckoutPaymentRecord | null>(null);
  const [editAmount, setEditAmount] = useState<number>(0);
  const [editMethod, setEditMethod] = useState('Cash');
  const [editReference, setEditReference] = useState('');
  const [editNotes, setEditNotes] = useState('');
  const [editDate, setEditDate] = useState('');
  const [editAmountReason, setEditAmountReason] = useState('');
  const [updatingPayment, setUpdatingPayment] = useState(false);
  const [deletingPaymentId, setDeletingPaymentId] = useState<number | null>(null);
  const [dateAdjustPayment, setDateAdjustPayment] = useState<CheckoutPaymentRecord | null>(null);

  // Reason-gated actions: voiding a payment, reverting a deposit refund and
  // restoring a cancelled deposit all require a staff reason (the backend
  // rejects them without one), so each opens the ReasonDialog first.
  const [reasonPrompt, setReasonPrompt] = useState<
    | { kind: 'void'; payment: CheckoutPaymentRecord }
    | { kind: 'revertRefund' }
    | { kind: 'restoreDeposit' }
    | null
  >(null);

  // Read-only void preview for the payment in the void prompt: when the
  // night audit already closed its day the dialog warns that a reversal
  // posts automatically (so staff do not also adjust it by hand).
  const [voidPreview, setVoidPreview] = useState<PaymentVoidPreview | null>(null);
  const voidPromptPaymentId = reasonPrompt?.kind === 'void' ? reasonPrompt.payment.id : null;
  useEffect(() => {
    setVoidPreview(null);
    if (voidPromptPaymentId === null) return;
    let cancelled = false;
    InvoicesService.getVoidPreview(voidPromptPaymentId)
      .then((preview) => {
        if (!cancelled && preview?.payment_id === voidPromptPaymentId) setVoidPreview(preview);
      })
      // The preview is advisory only; the void itself still works without it.
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [voidPromptPaymentId]);

  // Deposit waive state — the local flag bridges the gap between a
  // successful waive-path cancel and the booking-mirror refetch (the hook
  // derives `mirrorDue` off the booking prop, which lags one invalidation).
  const [depositWaived, setDepositWaived] = useState(false);
  const [depositWaiveReason, setDepositWaiveReason] = useState('');

  // Editable daily rates UI state
  const [editingRates, setEditingRates] = useState(false);
  const [rateDrafts, setRateDrafts] = useState<Record<string, string>>({});
  const [savingRates, setSavingRates] = useState(false);

  // Derived charges (pure calculation, no state mutation needed)
  useErpWasmReady();
  const charges: ChargesBreakdown = booking
    ? calculateChargesFromInputs(booking, roomPrice, hotelSettings, editableDailyRates)
    : emptyCharges;

  useEffect(() => {
    if (open) {
      void preloadPricingWasm();
    }
  }, [open]);



  // Reset UI state when booking id / open changes (preserving state across live refetches of the same booking)
  useEffect(() => {
    const targetBooking = latestBookingRef.current;
    if (open && targetBooking) {
      setEditingRates(false);
      setRateDrafts({});
      setCheckoutStep('preview');
      setShowPaymentForm(true);
      setPaymentAmount(0);
      const bookingPaymentMethod = targetBooking.payment_method
        ? formatStatusLabel(targetBooking.payment_method)
        : 'Cash';
      const bookingIsGroup = Boolean(targetBooking.group_number) && !isLedgerView;
      const settingsMethods = paymentMethodsRef.current;
      const availableMethods = bookingIsGroup ? getGroupPayMethods(settingsMethods) : settingsMethods;
      const matchedBookingMethod = bookingIsGroup
        ? availableMethods.find(
            (method) =>
              paymentMethodsMatch(method, targetBooking.payment_method)
              || paymentMethodsMatch(method, bookingPaymentMethod),
          )
        : undefined;
      const initialMethodBase = bookingIsGroup
        ? (matchedBookingMethod ?? defaultGroupPayMethod(availableMethods))
        : bookingPaymentMethod;
      // Online bookings: the channel tender until its payout is recorded,
      // then a desk tender for the remainder (e.g. an upgrade difference).
      setPaymentMethod(initialRoomMethod(
        getSettlementLock(targetBooking),
        availableMethods,
        initialMethodBase,
        getRoomMethodContext(targetBooking),
      ));
      setPaymentReference('');
      setPaymentNotes('');
      setDepositWaived(false);
      setDepositWaiveReason('');
    }
  }, [open, bookingIdForReset, isLedgerView]);

  // Pre-fill payment amount with the outstanding balance. For a city-ledger
  // invoice that balance comes from the ledger (the receipt's authoritative
  // balance_due); otherwise it's the booking total minus payments collected.
  useEffect(() => {
    if (!open || !booking) return;
    const balance = isLedgerView && ledger
      ? toMoneyNumber(ledger.balance_due)
      : subtractMoney(charges.grandTotal, settledPaymentsTotal(payments));
    if (isPositiveMoney(balance)) {
      setPaymentAmount(balance);
    }
  }, [open, booking, charges.grandTotal, payments, isLedgerView, ledger]);

  // Only bill-settling payments reduce the balance. Deposit-type rows
  // (`deposit`, `deposit_forfeited`) are held/kept collateral, never bill
  // payment — counting them is what produced the false "Overpayment" incident.
  const paymentRowsTotal = settledPaymentsTotal(payments);
  // For a company city-ledger invoice the ledger is the source of truth for the
  // invoiced amount and outstanding balance (per CLAUDE.md the backend is the
  // sole authority for company ledger rows). The booking-derived charges are
  // only a line-item breakdown and can diverge after manual ledger adjustments,
  // so the header total and balance due mirror the ledger to match the receipt.
  const displayTotal = isLedgerView && ledger ? toMoneyNumber(ledger.amount) : charges.grandTotal;
  const balanceDue = isLedgerView && ledger
    ? toMoneyNumber(ledger.balance_due)
    : subtractMoney(charges.grandTotal, paymentRowsTotal);
  const hasBalanceDue = isPositiveMoney(balanceDue);
  const isCompanyBilling = Boolean(booking?.company_name?.trim());
  // A grouped room settles every unpaid non-company room in the group together
  // via POST /bookings/{id}/group/pay rather than a single-room payment.
  const isGroupedBooking = Boolean(booking?.group_number) && !isLedgerView;
  const isGroupRoomCharge = isGroupedBooking && !isCompanyBilling;
  const hideDeskPaymentForCompanyGroup = isGroupedBooking && isCompanyBilling;
  const canRecordGroupPayment = hasPermission('payments:create') || hasPermission('payments:manage');
  const groupPaymentMethods = React.useMemo(
    () => getGroupPayMethods(hotelSettings.payment_methods),
    [hotelSettings.payment_methods],
  );
  const groupQuery = useQuery({
    queryKey: ['bookings', 'group', Number(booking?.id)],
    queryFn: () => fetchBookingGroup(booking!.id),
    enabled: open && isGroupRoomCharge && Boolean(booking?.id),
  });
  const hasAuthoritativeGroupBalance =
    Boolean(groupQuery.data?.group)
    && groupQuery.data?.remaining_balance != null
    && !groupQuery.isError;
  const liveGroupRooms = (groupQuery.data?.rooms ?? []).filter(
    (room) => room.status !== 'voided' && room.status !== 'comp_void',
  );
  const unpaidGroupRooms = liveGroupRooms.filter((room) =>
    room.status !== 'no_show'
    && !room.is_company_billed
    && (room.balance_due != null
      ? isPositiveMoney(toMoneyNumber(room.balance_due))
      : ['unpaid', 'unpaid_deposit', 'partial'].includes(room.payment_status)),
  );
  const currentGroupRoom = liveGroupRooms.find(
    (room) => String(room.booking_id) === String(booking?.id),
  );
  const groupClaimOpen = liveGroupRooms.some((room) => room.status === 'pending_confirmation');
  const groupRemainingBalance = hasAuthoritativeGroupBalance
    ? toMoneyNumber(groupQuery.data!.remaining_balance!)
    : 0;
  const hasGroupPaymentDue = hasAuthoritativeGroupBalance
    ? (isPositiveMoney(groupRemainingBalance)
        || (currentGroupRoom?.balance_due != null && isPositiveMoney(toMoneyNumber(currentGroupRoom.balance_due))))
    : hasBalanceDue;
  const groupNumberDisplay = groupQuery.data?.group?.group_number ?? booking?.group_number ?? '';
  // Room-charge tender rule (settlement lock) for the record-payment form.
  const roomSettlementLock = React.useMemo(() => getSettlementLock(booking), [booking]);
  const liveRoomChannelPaid = paymentsLoaded
    ? hasChannelPayout(roomSettlementLock, null, payments)
    : hasChannelPayout(roomSettlementLock, booking, payments);
  const roomChannelPaid = isGroupRoomCharge && roomSettlementLock.kind === 'locked'
    ? (hasAuthoritativeGroupBalance && unpaidGroupRooms.length > 0
        ? unpaidGroupRooms.every((room) =>
            String(room.booking_id) === String(booking?.id)
              ? liveRoomChannelPaid
              : Boolean(room.channel_payout_recorded),
          )
        : false)
    : liveRoomChannelPaid;
  const roomMethodAllowed = isLedgerView
    || isRoomMethodAllowed(roomSettlementLock, paymentMethod, getRoomMethodContext(booking, roomChannelPaid));
  // Re-preset the tender whenever settlement-lock payout status changes
  // (including when voiding a channel payout re-locks the form).
  useEffect(() => {
    if (!open || !booking || isLedgerView || roomSettlementLock.kind === 'unlocked') return;
    const settingsMethods = paymentMethodsRef.current;
    const availableMethods = isGroupRoomCharge ? getGroupPayMethods(settingsMethods) : settingsMethods;
    setPaymentMethod((current) => initialRoomMethod(
      roomSettlementLock,
      availableMethods,
      current,
      getRoomMethodContext(booking, roomChannelPaid),
    ));
  }, [open, booking, isLedgerView, roomChannelPaid, isGroupRoomCharge, roomSettlementLock]);
  const canShowPaymentAction =
    !readOnly
    && !editingPayment
    && !hideDeskPaymentForCompanyGroup
    && (isGroupRoomCharge ? (canRecordGroupPayment && (hasGroupPaymentDue || groupQuery.isError)) : hasBalanceDue);
  const requiresFullPaymentBeforeCheckout = !isCompanyBilling && hasBalanceDue;
  const completedPayments = payments.filter(
    (payment) => payment.payment_status === 'completed' && !isDepositLikePayment(payment),
  );
  const depositPayments = payments.filter(
    (payment) => payment.payment_status === 'completed' && isDepositLikePayment(payment),
  );
  const refundedPayments = payments.filter((payment) => payment.payment_status === 'refunded');
  // Voided rows stay on the folio as a record (never deleted) — shown muted
  // with who voided them, when and why, and excluded from every total.
  const voidedPayments = payments.filter((payment) => payment.payment_status === 'void');

  // Deposit resolution — derivation (collected/refunded/forfeited/remaining,
  // status enum) and the mutations all live in the hook; the modal keeps the
  // confirm-dialog orchestration and the waive flag above. The booking
  // mirror's own waive detection keeps the legacy `payment_note` convention
  // ('Deposit waived: …' was written that way before resolution statuses).
  const {
    deposit: depositResolution,
    completedDepositCount,
    refunding: refundingDeposit,
    forfeiting: forfeitingDeposit,
    cancelling: cancellingDeposit,
    reverting: revertingRefund,
    restoring: restoringDeposit,
    refund: refundDeposit,
    forfeit: forfeitDeposit,
    cancelUncollected,
    revertRefund,
    restoreDeposit,
  } = useDepositResolution({
    booking,
    payments,
    depositWaived: depositWaived || Boolean(booking?.payment_note?.includes('waived')),
    reloadPayments,
    setError,
    invalidateInvoiceState,
  });

  // Resolution permission gates — `cancel` mirrors the hook's auto-route on
  // the same completed-row count: rows → per-row void (`payments:delete`);
  // no rows → the booking-mirror waive (`bookings:update`).
  const canRefundOrForfeitDeposit = hasPermission('payments:refund');
  const canCancelDeposit = completedDepositCount > 0
    ? hasPermission('payments:delete')
    : hasPermission('bookings:update');
  const canRevertDepositRefund = hasPermission('payments:manage');
  const canRestoreDeposit = hasPermission('payments:delete');
  // Every void — posted payments included — rides payments:delete ("Void
  // payments", held by reception); only un-forfeiting a completed
  // deposit_forfeited row still needs payments:manage. City-ledger payments
  // are deleted on the ledger under ledgers:manage. The button only renders
  // for users the backend would allow.
  const canVoidPayment = (payment: CheckoutPaymentRecord): boolean => {
    if (isLedgerView) return hasPermission('ledgers:manage');
    if (payment.payment_status === 'completed' && payment.payment_type === 'deposit_forfeited') {
      return hasPermission('payments:manage');
    }
    return hasPermission('payments:delete');
  };
  const canAdjustPaymentDate =
    hasPermission('payments:manage')
    && !isLedgerView
    && !['voided', 'comp_void'].includes(booking?.status ?? '');

  const handleRecordPayment = async () => {
    if (!booking || editingRates || savingRates || paymentsLoadError) return;
    if (isGroupRoomCharge) {
      if (
        !canRecordGroupPayment
        || !hasAuthoritativeGroupBalance
        || !isPositiveMoney(groupRemainingBalance)
        || groupClaimOpen
        || groupQuery.isFetching
        || !paymentMethod.trim()
      ) return;
      const submittedBookingId = String(booking.id);
      const submittedMethod = paymentMethod.trim();
      const currentRoomWasUnpaid = unpaidGroupRooms.some(
        (room) => String(room.booking_id) === submittedBookingId,
      );
      try {
        setRecordingPayment(true);
        setError(null);
        await payBookingGroup(submittedBookingId, {
          payment_method: submittedMethod,
          transaction_reference: paymentReference.trim() || null,
          notes: paymentNotes.trim() || null,
          expected_amount: groupRemainingBalance.toFixed(2),
        });
        await invalidateInvoiceStateFor(submittedBookingId);
        if (activeBookingIdRef.current !== submittedBookingId) return;
        if (currentRoomWasUnpaid) {
          setCurrentRoomPaidMethod(submittedMethod);
        }
        await reloadPayments();
        if (activeBookingIdRef.current !== submittedBookingId) return;
        setShowPaymentForm(false);
        setPaymentReference('');
        setPaymentNotes('');
      } catch (err) {
        await invalidateInvoiceStateFor(submittedBookingId);
        if (activeBookingIdRef.current === submittedBookingId) {
          setError(toApiError(err, t('checkout.errors.recordPayment')).message);
        }
      } finally {
        if (activeBookingIdRef.current === submittedBookingId) {
          setRecordingPayment(false);
        }
      }
      return;
    }
    if (!isPositiveMoney(paymentAmount)) return;
    const amount = toMoneyNumber(paymentAmount);
    const paymentMethodValue = isLedgerView ? paymentMethod.trim() : paymentMethod;
    const paymentReferenceValue = isLedgerView
      ? normalizeLedgerPaymentText(paymentReference)
      : paymentReference || undefined;
    const notes = isLedgerView ? normalizeLedgerPaymentText(paymentNotes) : paymentNotes || undefined;
    const paymentDateValue = isLedgerView ? normalizeLedgerPaymentText(paymentDate) : paymentDate || undefined;
    const attempt = getIdempotencyAttempt(paymentAttemptRef.current, JSON.stringify({
      kind: isLedgerView ? 'ledger-payment' : 'booking-payment',
      id: isLedgerView ? ledger?.id : Number(booking.id),
      amount: amount.toFixed(2),
      payment_method: paymentMethodValue,
      payment_type: undefined,
      payment_reference: paymentReferenceValue,
      receipt_number: undefined,
      notes,
      payment_date: paymentDateValue,
    }));
    paymentAttemptRef.current = attempt;
    try {
      setRecordingPayment(true);
      if (isLedgerView && ledger) {
        // City-ledger invoice: post against the customer ledger, not the booking.
        await LedgerService.createLedgerPayment(ledger.id, {
          payment_amount: amount,
          payment_method: paymentMethodValue,
          payment_reference: paymentReferenceValue,
          notes,
          payment_date: paymentDateValue,
          idempotency_key: attempt.key,
        });
        await reloadPayments();
        onLedgerPaymentsChanged?.();
      } else {
        const newPayment = await InvoicesService.recordPayment({
          booking_id: Number(booking.id),
          amount,
          payment_method: paymentMethodValue,
          transaction_reference: paymentReferenceValue,
          notes,
          payment_date: paymentDateValue,
          idempotency_key: attempt.key,
        });
        setPayments(prev => [...prev, newPayment]);
        invalidateInvoiceState();
      }
      // Review finding I2: the attempt is released only after every step that
      // can throw. Clearing it right after the POST meant a failing refetch
      // fell into the catch below, showed "Failed to record payment" for a
      // payment that had in fact committed, and left the retry to mint a NEW
      // key -- charging the guest twice. While it is retained, an identical
      // retry replays server-side instead.
      paymentAttemptRef.current = null;
      setShowPaymentForm(false);
      setPaymentAmount(0);
      setPaymentReference('');
      setPaymentNotes('');
      setPaymentDate(formatLocalDate());
    } catch (err) {
      setError(err instanceof Error && err.message ? err.message : t('checkout.errors.recordPayment'));
    } finally {
      setRecordingPayment(false);
    }
  };

  const handleStartEdit = (payment: CheckoutPaymentRecord) => {
    setEditingPayment(payment);
    setEditAmount(toMoneyNumber(payment.total_amount));
    const storedMethod = payment.payment_method || '';
    const matchedMethod = hotelSettings.payment_methods.find(
      (method) => method.toLowerCase() === storedMethod.toLowerCase(),
    );
    setEditMethod(matchedMethod || storedMethod || 'Cash');
    setEditReference(payment.transaction_reference || '');
    setEditNotes(payment.notes || '');
    setEditDate(formatPaymentDateForInput(payment));
    setEditAmountReason('');
  };

  const handleCancelEdit = () => {
    setEditingPayment(null);
    setEditAmount(0);
    setEditMethod('Cash');
    setEditReference('');
    setEditNotes('');
    setEditDate('');
    setEditAmountReason('');
  };

  const handleUpdatePayment = async () => {
    if (!editingPayment) return;
    // Deposit-like rows admit only a method correction — their amount and
    // date are immutable once posted, so the positive-amount gate applies
    // just to the full edit form. A posted bill payment's amount can change,
    // and that change needs a staff reason.
    const depositLike = isDepositLikePayment(editingPayment);
    const amountChanged = compareMoney(editAmount, editingPayment.total_amount) !== 0;
    const methodChanged =
      editMethod.trim().toLowerCase() !== (editingPayment.payment_method || '').trim().toLowerCase();
    if (!depositLike && !isPositiveMoney(editAmount)) return;
    if (!isLedgerView && !depositLike && (amountChanged || methodChanged) && !isValidStaffReason(editAmountReason)) return;
    try {
      setUpdatingPayment(true);
      if (isLedgerView && ledger) {
        await LedgerService.updateLedgerPayment(ledger.id, editingPayment.id, {
          payment_date: editDate || formatLocalDate(),
          payment_amount: editAmount,
          payment_method: editMethod,
          payment_reference: editReference || undefined,
          notes: editNotes || undefined,
        });
        await reloadPayments();
        onLedgerPaymentsChanged?.();
      } else if (depositLike) {
        // Method-only correction: PATCH /payments rejects amount/date edits
        // on posted deposit rows, so the request sends just the tender.
        const updatedPayment = await InvoicesService.updatePayment(editingPayment.id, {
          payment_method: editMethod,
        });
        setPayments(prev => prev.map(p => p.id === editingPayment.id ? updatedPayment : p));
        invalidateInvoiceState();
      } else {
        // Payment date stays immutable in this form (Manager/Admin use the
        // dedicated date adjustment flow). Amount and method can be corrected
        // with a mandatory staff reason; notes and reference stay editable.
        const correction: {
          amount: number;
          payment_method?: string;
          transaction_reference?: string;
          notes?: string;
          amount_change_reason?: string;
          method_change_reason?: string;
        } = { amount: editAmount };
        if (methodChanged) {
          correction.payment_method = editMethod;
          correction.method_change_reason = editAmountReason.trim();
        }
        if (editReference) correction.transaction_reference = editReference;
        if (editNotes) correction.notes = editNotes;
        if (amountChanged) correction.amount_change_reason = editAmountReason.trim();
        const updatedPayment = await InvoicesService.updatePayment(editingPayment.id, correction);
        setPayments(prev => prev.map(p => p.id === editingPayment.id ? updatedPayment : p));
        invalidateInvoiceState();
      }
      handleCancelEdit();
    } catch (err) {
      setError(err instanceof Error && err.message ? err.message : t('checkout.errors.updatePayment'));
    } finally {
      setUpdatingPayment(false);
    }
  };

  // City-ledger receipts delete the ledger payment (the ledger owns its own
  // reversal rules); booking payments are voided with a reason instead.
  const handleDeleteLedgerPayment = async (paymentId: number) => {
    if (!ledger) return;
    const accepted = await confirm({
      title: t('ledger.confirm.deletePayment.title'),
      message: t('ledger.confirm.deletePayment.message'),
      confirmText: t('ledger.confirm.deletePayment.confirmText'),
      severity: 'error',
    });
    if (!accepted) return;
    try {
      setDeletingPaymentId(paymentId);
      await LedgerService.deleteLedgerPayment(ledger.id, paymentId);
      await reloadPayments();
      onLedgerPaymentsChanged?.();
    } catch (err) {
      setError(err instanceof Error && err.message ? err.message : t('checkout.errors.voidPayment'));
    } finally {
      setDeletingPaymentId(null);
    }
  };

  const handleVoidPaymentClick = (payment: CheckoutPaymentRecord) => {
    if (isLedgerView) {
      void handleDeleteLedgerPayment(payment.id);
      return;
    }
    setReasonPrompt({ kind: 'void', payment });
  };

  const handleVoidPayment = async (payment: CheckoutPaymentRecord, reason: string) => {
    try {
      setDeletingPaymentId(payment.id);
      setError(null);
      await InvoicesService.voidPayment(payment.id, reason);
      if (!isDepositLikePayment(payment)) {
        setCurrentRoomPaidMethod(null);
      }
      // Reload rather than drop the row locally: the voided row stays on the
      // folio (with its reason/actor/time) and the balance recomputes.
      await reloadPayments();
      if (isGroupRoomCharge && booking) {
        await queryClient.cancelQueries({ queryKey: ['bookings', 'group', Number(booking.id)] });
      }
      await invalidateInvoiceState();
      setShowPaymentForm(true);
    } catch (err) {
      setError(err instanceof Error && err.message ? err.message : t('checkout.errors.voidPayment'));
    } finally {
      setDeletingPaymentId(null);
    }
  };

  const handleReasonConfirm = (reason: string) => {
    const prompt = reasonPrompt;
    setReasonPrompt(null);
    if (!prompt) return;
    if (prompt.kind === 'void') {
      void handleVoidPayment(prompt.payment, reason);
    } else if (prompt.kind === 'revertRefund') {
      void revertRefund(reason);
    } else {
      void restoreDeposit(reason);
    }
  };

  // The destructive confirms stay in the modal per the hook contract — the
  // section fires its callbacks directly (forfeit's review step is its own
  // confirmation inside the panel).
  const handleRefundDeposit = (input: DepositRefundInput) => {
    void refundDeposit(input);
  };

  const handleForfeitDeposit = (input: DepositForfeitInput) => {
    void forfeitDeposit(input);
  };

  // Cancelling marks the deposit "not collected": with completed deposit
  // rows the hook voids each (kept server-side as 'void', restorable via
  // Restore); with none it waives the booking mirror. The section collects
  // the required reason first.
  const handleCancelDeposit = async (reason: string) => {
    const hadCompletedDepositRows = completedDepositCount > 0;
    const accepted = await confirm({
      title: t('checkout.confirm.cancelDeposit.title'),
      message: hadCompletedDepositRows
        ? t('checkout.confirm.cancelDeposit.messageCollected')
        : t('checkout.confirm.cancelDeposit.messageUncollected'),
      confirmText: t('checkout.confirm.cancelDeposit.confirmText'),
      severity: 'warning',
    });
    if (!accepted) return;
    const cancelled = await cancelUncollected(reason);
    if (cancelled && !hadCompletedDepositRows) {
      // Waive path: flag it locally until the booking refetch lands — the
      // mirror still asserts the deposit while the invalidation is in flight.
      setDepositWaived(true);
      setDepositWaiveReason(reason);
    }
  };

  const handleRevertDepositRefund = () => {
    setReasonPrompt({ kind: 'revertRefund' });
  };

  const handleRestoreDeposit = () => {
    setReasonPrompt({ kind: 'restoreDeposit' });
  };

  const handleConfirmCheckout = async () => {
    try {
      setLoading(true);
      setError(null);

      // Save daily rates if edited but not yet saved
      if (booking && editingRates && Object.keys(editableDailyRates).length > 0) {
        const saved = await handleSaveDailyRates();
        if (!saved) {
          return;
        }
      }

      if (requiresFullPaymentBeforeCheckout) {
        setError(t('checkout.errors.settleFirst'));
        return;
      }

      await onConfirmCheckout?.(undefined, isGroupRoomCharge ? (currentRoomPaidMethod ?? undefined) : paymentMethod);
      onClose();
    } catch (err) {
      setError(err instanceof Error && err.message ? err.message : t('checkout.errors.processCheckout'));
    } finally {
      setLoading(false);
    }
  };

  const handleSaveDailyRates = async (): Promise<boolean> => {
    if (!booking) return false;
    try {
      setSavingRates(true);
      const rateValues = Object.values(editableDailyRates).map((r) => toMoneyNumber(r || 0));
      const totalFromRates = sumMoney(rateValues);
      await BookingsService.updateBooking(booking.id, {
        daily_rates: editableDailyRates,
        room_rate_override: rateValues.length > 0 ? divideMoney(totalFromRates, rateValues.length) : 0,
      });
      if (isGroupRoomCharge && booking) {
        await queryClient.cancelQueries({ queryKey: ['bookings', 'group', Number(booking.id)] });
      }
      await invalidateInvoiceState();
      setRateDrafts({});
      setEditingRates(false);
      return true;
    } catch (err) {
      setError(err instanceof Error && err.message ? err.message : t('checkout.errors.saveDailyRates'));
      return false;
    } finally {
      setSavingRates(false);
    }
  };

  const handleProceedToConfirm = () => {
    setCheckoutStep('confirm');
  };

  const handleBackToPreview = () => {
    setCheckoutStep('preview');
  };

  const handleDownloadPdf = () => {
    if (!booking) return;
    void downloadCheckoutFolioPdf({
      booking,
      hotelSettings,
      guestCompanyName,
      guestAddress,
      guestPhone,
      guestIcNumber,
      payments,
      charges,
      editableDailyRates,
      depositRefunded,
      depositWaived: depositWaived || depositResolution.status === 'waived',
      depositWaiveReason,
      depositForfeited:
        depositResolution.status === 'forfeited'
        || depositResolution.status === 'partially_forfeited',
      balanceDue,
      isHourlyBooking,
      nights: calculateNights(),
      actualCheckoutDate: getActualCheckoutDate(),
      isEarlyCheckout: isEarlyCheckout(),
      isLateCheckout: isLateCheckout(),
      formatBookingStatus,
      formatCurrency,
    });
  };

  const handlePrint = () => {
    // Get the invoice content
    const invoiceContent = document.getElementById('printable-invoice');
    if (!invoiceContent) return;

    // Create an iframe for printing (works better in Tauri desktop apps)
    const printFrame = document.createElement('iframe');
    printFrame.style.position = 'absolute';
    printFrame.style.top = '-10000px';
    printFrame.style.left = '-10000px';
    printFrame.style.width = '0';
    printFrame.style.height = '0';
    document.body.appendChild(printFrame);

    const printDoc = printFrame.contentDocument || printFrame.contentWindow?.document;
    if (!printDoc) {
      document.body.removeChild(printFrame);
      return;
    }

    // Write the invoice HTML with styles
    printDoc.open();
    printDoc.write(`
      <!DOCTYPE html>
      <html>
        <head>
          <meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src 'self' data:;" />
          <title>Invoice - ${escapeHtml(String(booking?.invoice_number || booking?.folio_number || `#${booking?.id ?? ''}`))}</title>
          <style>
            * {
              margin: 0;
              padding: 0;
              box-sizing: border-box;
            }
            body {
              font-family: Arial, sans-serif;
              padding: 20px;
              color: ${paperTokens.text};
            }
            .invoice-header {
              text-align: center;
              margin-bottom: 30px;
              border-bottom: 2px solid ${paperTokens.accent};
              padding-bottom: 20px;
            }
            .invoice-header h1 {
              color: ${paperTokens.accentText};
              font-size: 28px;
              margin-bottom: 5px;
            }
            .invoice-header p {
              color: ${paperTokens.textSecondary};
              font-size: 14px;
            }
            .invoice-meta {
              display: flex;
              justify-content: space-between;
              margin-bottom: 30px;
            }
            .invoice-meta div {
              flex: 1;
            }
            .invoice-meta h3 {
              font-size: 14px;
              color: ${paperTokens.accentText};
              margin-bottom: 10px;
              text-transform: uppercase;
            }
            .invoice-meta p {
              font-size: 13px;
              margin: 5px 0;
              line-height: 1.6;
            }
            .invoice-meta .label {
              color: ${paperTokens.textSecondary};
              display: inline-block;
              min-width: 120px;
            }
            .invoice-meta .value {
              font-weight: 600;
              color: ${paperTokens.text};
            }
            table {
              width: 100%;
              border-collapse: collapse;
              margin: 20px 0;
            }
            th {
              background-color: ${paperTokens.accent};
              color: ${paperTokens.onAccent};
              padding: 12px;
              text-align: left;
              font-size: 13px;
              text-transform: uppercase;
            }
            td {
              padding: 12px;
              border-bottom: 1px solid ${paperTokens.border};
              font-size: 13px;
            }
            .amount {
              text-align: right;
              font-weight: 600;
            }
            .subtotal-row td {
              border-top: 2px solid ${paperTokens.border};
              font-weight: 600;
              padding-top: 15px;
            }
            .refund-row td {
              color: ${paperTokens.success};
            }
            .penalty-row td {
              color: ${paperTokens.danger};
            }
            .total-row {
              background-color: ${paperTokens.surfaceSunken};
            }
            .total-row td {
              border-top: 3px double ${paperTokens.accent};
              font-size: 16px;
              font-weight: 700;
              padding: 15px 12px;
              color: ${paperTokens.accentText};
            }
            .notes {
              margin-top: 30px;
              padding: 15px;
              background-color: ${paperTokens.warningBg};
              border-left: 4px solid ${paperTokens.warning};
              font-size: 12px;
              line-height: 1.6;
            }
            .notes strong {
              display: block;
              margin-bottom: 5px;
              color: ${paperTokens.warning};
            }
            .success-note {
              background-color: ${paperTokens.successBg};
              border-left-color: ${paperTokens.success};
            }
            .success-note strong {
              color: ${paperTokens.success};
            }
            .footer {
              margin-top: 40px;
              text-align: center;
              padding-top: 20px;
              border-top: 1px solid ${paperTokens.border};
              font-size: 12px;
              color: ${paperTokens.textSecondary};
            }
            .footer strong {
              display: block;
              font-size: 14px;
              color: ${paperTokens.accentText};
              margin-bottom: 5px;
            }
            @media print {
              body {
                padding: 0;
              }
            }
          </style>
        </head>
        <body>
          ${invoiceContent.innerHTML}
        </body>
      </html>
    `);
    printDoc.close();

    // Wait for content to load, then print
    setTimeout(() => {
      printFrame.contentWindow?.focus();
      printFrame.contentWindow?.print();

      // Clean up the iframe after printing
      setTimeout(() => {
        document.body.removeChild(printFrame);
      }, 1000);
    }, 250);
  };

  if (!booking) return null;

  const isHourlyBooking = booking.post_type === 'hourly' || booking.check_in_date === booking.check_out_date;

  const calculateNights = () => {
    if (isHourlyBooking) return 0;
    const checkIn = parseLocalDate(booking.check_in_date);
    const checkOut = parseLocalDate(booking.check_out_date);
    return Math.max(0, Math.round((checkOut.getTime() - checkIn.getTime()) / (1000 * 60 * 60 * 24)));
  };

  // Get actual checkout date from booking data
  const getActualCheckoutDate = (): Date => {
    if (booking.actual_check_out) {
      return parseLocalDate(booking.actual_check_out);
    }
    return parseLocalDate(booking.check_out_date);
  };

  // Compare the actual checkout date against the scheduled checkout date
  // (date-only in hotel timezone). Drives the "Early"/"Late" badge and the
  // "Scheduled" line so the invoice explains any divergence between the two
  // dates instead of silently showing a range that doesn't match the nights charged.
  const getCheckoutVariance = (): 'early' | 'late' | null => {
    const actualIso = toHotelDateString(getActualCheckoutDate());
    const scheduledIso = toHotelDateString(booking.check_out_date);
    if (!actualIso || !scheduledIso) return null;
    if (actualIso < scheduledIso) return 'early';
    if (actualIso > scheduledIso) return 'late';
    return null;
  };
  const isEarlyCheckout = () => getCheckoutVariance() === 'early';
  const isLateCheckout = () => getCheckoutVariance() === 'late';

  const formatBookingStatus = (status?: string) => statusLabel(t, 'booking', status);

  // Bill balance strip — explicit wording instead of the bare "Fully Paid"/
  // "Balance Due" labels: a held deposit is collateral owed to the guest,
  // so the bill's own state must read unambiguously next to it.
  const billBalanceLabel = !hasBalanceDue
    ? t('status:ledger.paid')
    : isPositiveMoney(paymentRowsTotal)
      ? t('status:ledger.partially_paid')
      : t('status:ledger.outstanding');

  // Checkout readiness — one strip states every unmet condition, replacing
  // the old scattered deposit alerts (and the confirm step's duplicate).
  // The same derived values drive the action buttons' disabled state; the
  // backend checkout gate stays authoritative.
  const depositHeld = isPositiveMoney(depositResolution.remaining)
    ? depositResolution.remaining
    : depositResolution.mirrorDue;
  const blockers: string[] = [];
  if (paymentsLoadError) {
    blockers.push(t('checkout.errors.loadPayments'));
  }
  if (depositResolution.status === 'pending') {
    blockers.push(t('checkout.blocker.resolveDeposit', { amount: formatCurrency(depositHeld) }));
  }
  if (requiresFullPaymentBeforeCheckout) {
    blockers.push(t('checkout.blocker.settleBalance', { amount: formatCurrency(balanceDue) }));
  }
  // Resolved-state wording shared by the readiness strip and the confirm
  // step's deposit row. 'none' returns '' (no deposit line at all).
  const depositResolutionWording = (() => {
    switch (depositResolution.status) {
      case 'refunded':
        return depositResolution.refundMethod
          ? t('deposit.wording.refundedVia', { amount: formatCurrency(depositResolution.refunded), method: depositResolution.refundMethod })
          : t('deposit.wording.refunded', { amount: formatCurrency(depositResolution.refunded) });
      case 'forfeited':
        return t('deposit.wording.forfeited', { amount: formatCurrency(depositResolution.forfeited) });
      case 'partially_forfeited':
        return isPositiveMoney(depositResolution.refunded)
          ? t('deposit.wording.partiallyForfeitedRefund', { forfeited: formatCurrency(depositResolution.forfeited), refunded: formatCurrency(depositResolution.refunded) })
          : t('deposit.wording.partiallyForfeited', { amount: formatCurrency(depositResolution.forfeited) });
      case 'cancelled':
      case 'waived':
        return t('deposit.wording.cancelled');
      case 'pending':
        return t('deposit.wording.pending', { amount: formatCurrency(depositHeld) });
      default:
        return '';
    }
  })();
  // A positive balance is only compatible with readiness under company
  // billing, where the bill posts to the company ledger instead.
  const billWording = hasBalanceDue ? t('checkout.billToLedger') : t('checkout.billPaid');
  const readinessMessage = blockers.length
    ? t('checkout.notReady', { reasons: blockers.join(' · ') })
    : t('checkout.ready', {
        summary: billWording + (depositResolutionWording ? ` · ${t('deposit.summary', { status: depositResolutionWording })}` : ''),
      });
  // Suppressed in readOnly — a read-only receipt isn't a checkout, so it
  // shouldn't carry "Checkout is not ready"/"Ready for checkout" framing.
  const readinessStrip = readOnly ? null : (
    <Alert severity={blockers.length ? 'warning' : 'success'} sx={{ mb: 2 }}>
      <Typography variant="body2" sx={{ fontWeight: 600 }}>
        {readinessMessage}
      </Typography>
    </Alert>
  );

  return (
    <Dialog open={open} onClose={onClose} maxWidth="md" fullWidth fullScreen={isPhone}>
      <DialogTitle>
        <Box
          sx={{
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between"
          }}>
          <Box
            sx={{
              display: "flex",
              alignItems: "center"
            }}>
            <ReceiptIcon sx={{ mr: 1, color: 'primary.main' }} />
            <Typography variant="h6">
              {readOnly
                ? t('checkout.titleInvoice')
                : checkoutStep === 'preview'
                  ? t('checkout.titlePreview')
                  : t('checkout.titleConfirm')}
            </Typography>
          </Box>
          <Chip
            label={booking.folio_number || `#${booking.id}`}
            color="primary"
            size="small"
            variant="outlined"
          />
        </Box>
      </DialogTitle>
      <DialogContent dividers>
        {(readOnly || checkoutStep === 'preview') ? (
          // STEP 1: Invoice Preview — the paper document on a paper surface
          // (print identity is intentionally light; see docs/design-system.md).
          // PaperIsland re-themes everything inside to the warm-paper palette.
          (<PaperIsland sx={{ fontFamily: 'Arial, sans-serif', color: 'var(--hotel-text)', bgcolor: 'var(--hotel-surface)', p: { xs: 1.5, sm: 3 }, borderRadius: 1 }}>
            {error && (
              <Alert severity="error" onClose={() => setError(null)} sx={{ mb: { xs: 2, sm: 3 } }}>
                {error}
              </Alert>
            )}
            {isPhone && readinessStrip}
            {!readOnly && (
              <Alert severity="info" sx={{ mb: { xs: 2, sm: 3 } }}>
                <Typography variant="body2" sx={{
                  fontWeight: 600
                }}>{t('checkout.reviewTitle')}</Typography>
                <Typography variant="caption">{t('checkout.reviewSubtitle')}</Typography>
              </Alert>
            )}
            {/* Company Billing Indicator */}
            {booking.company_id && booking.company_name && (
              <Alert
                severity="warning"
                icon={<BusinessIcon />}
                sx={{ mb: { xs: 2, sm: 3 } }}
              >
                <Typography variant="body2" sx={{
                  fontWeight: 600
                }}>
                  {t('checkout.companyBilling', { name: booking.company_name })}
                </Typography>
                <Typography variant="caption">
                  {t('checkout.companyBillingNoteCheckout')}
                </Typography>
              </Alert>
            )}
            <PhoneCollapsibleSection isPhone={isPhone} title={t('checkout.invoiceDetails')} collapseOnPhone>
            {/* Invoice Header */}
            <Box sx={{ textAlign: 'center', mb: { xs: 2.5, sm: 4 }, borderBottom: '2px solid var(--hotel-primary)', pb: 2 }}>
              <Typography variant="h4" sx={{ color: 'var(--hotel-primary-text)', fontWeight: 700, mb: 0.5, fontSize: { xs: '1.35rem', sm: '2.125rem' } }}>
                {hotelSettings.hotel_name}
              </Typography>
              <Typography variant="body2" sx={{
                color: "text.secondary"
              }}>
                {hotelSettings.hotel_address}
              </Typography>
              <Typography variant="body2" sx={{
                color: "text.secondary"
              }}>
                {t('checkout.phoneEmail', { phone: hotelSettings.hotel_phone, email: hotelSettings.hotel_email })}
              </Typography>
            </Box>
            {/* Invoice Meta */}
            <Grid container spacing={{ xs: 2, sm: 3 }} sx={{ mb: { xs: 2, sm: 3 } }}>
              <Grid size={{ xs: 12, md: 4 }}>
                <Typography variant="subtitle2" sx={{ color: 'var(--hotel-primary-text)', mb: 1, textTransform: 'uppercase' }}>{t('checkout.invoiceDetails')}</Typography>
                <Typography variant="body2" sx={{ mb: 0.5 }}>
                  <Box component="span" sx={{ color: 'var(--hotel-text-secondary)', display: 'inline-block', minWidth: { xs: 96, sm: 120 } }}>{t('checkout.field.invoiceNumber')}:</Box>
                  <Box component="span" sx={{ fontWeight: 600 }}>
                    {booking?.invoice_number || booking?.folio_number || `#${booking?.id}`}
                  </Box>
                </Typography>
                <Typography variant="body2" sx={{ mb: 0.5 }}>
                  <Box component="span" sx={{ color: 'var(--hotel-text-secondary)', display: 'inline-block', minWidth: { xs: 96, sm: 120 } }}>
                    {t('common:field.date')}:
                  </Box>
                  <Box component="span" sx={{ fontWeight: 600 }}>
                    {formatHotelDate(new Date())}
                  </Box>
                </Typography>
                <Typography variant="body2">
                  <Box component="span" sx={{ color: 'var(--hotel-text-secondary)', display: 'inline-block', minWidth: { xs: 96, sm: 120 } }}>
                    {t('common:field.status')}:
                  </Box>
                  <Box component="span" sx={{ fontWeight: 600 }}>
                    {formatBookingStatus(booking.status)}
                  </Box>
                </Typography>
              </Grid>

              <Grid size={{ xs: 12, md: 4 }}>
                <Typography variant="subtitle2" sx={{ color: 'var(--hotel-primary-text)', mb: 1.5, textTransform: 'uppercase' }}>
                  {t('checkout.guestInfo')}
                </Typography>
                {([
                  { label: t('common:field.name'), value: booking?.guest_name },
                  { label: t('ledger.field.room'), value: `${booking?.room_number} - ${booking?.room_type}` },
                  guestCompanyName ? { label: t('ledger.field.company'), value: guestCompanyName } : null,
                  guestPhone ? { label: t('common:field.phone'), value: guestPhone } : null,
                  guestIcNumber ? { label: t('checkout.field.idIc'), value: guestIcNumber } : null,
                  guestAddress ? { label: t('common:field.address'), value: guestAddress } : null,
                ] as Array<{ label: string; value: React.ReactNode } | null>)
                  .filter((item): item is { label: string; value: React.ReactNode } => item !== null)
                  .map((item) => (
                  <Box key={item.label} sx={{ display: 'flex', gap: 1, mb: 0.75 }}>
                    <Typography variant="body2" sx={{ color: 'var(--hotel-text-secondary)', minWidth: '72px', flexShrink: 0 }}>
                      {item.label}:
                    </Typography>
                    <Typography variant="body2" sx={{ fontWeight: 600, wordBreak: 'break-word' }}>
                      {item.value}
                    </Typography>
                  </Box>
                ))}
              </Grid>

              <Grid size={{ xs: 12, md: 4 }}>
                <Typography variant="subtitle2" sx={{ color: 'var(--hotel-primary-text)', mb: 1, textTransform: 'uppercase' }}>{t('checkout.stayDetails')}</Typography>
                <Typography variant="body2" sx={{ mb: 0.5 }}>
                  <Box component="span" sx={{ color: 'var(--hotel-text-secondary)', display: 'inline-block', minWidth: '80px' }}>
                    {t('checkout.checkIn')}:
                  </Box>
                  <Box component="span" sx={{ fontWeight: 600 }}>
                    {formatHotelDate(booking?.check_in_date)}
                  </Box>
                </Typography>
                <Typography variant="body2" component="div" sx={{ mb: 0.5 }}>
                  <Box component="span" sx={{ color: 'var(--hotel-text-secondary)', display: 'inline-block', minWidth: '80px' }}>
                    {t('checkout.checkOut')}:
                  </Box>
                  <Box component="span" sx={{ fontWeight: 600 }}>
                    {formatHotelDate(getActualCheckoutDate())}
                    {isEarlyCheckout() && (
                      <Chip label={t('checkout.early')} size="small" color="info" sx={{ ml: 1, height: 18, fontSize: '0.7rem' }} />
                    )}
                    {isLateCheckout() && (
                      <Chip label={t('checkout.late')} size="small" color="warning" sx={{ ml: 1, height: 18, fontSize: '0.7rem' }} />
                    )}
                  </Box>
                </Typography>
                {getCheckoutVariance() && (
                  <Typography variant="body2" sx={{ mb: 0.5 }}>
                    <Box component="span" sx={{ color: 'var(--hotel-text-secondary)', display: 'inline-block', minWidth: '80px' }}>
                      {t('checkout.scheduled')}:
                    </Box>
                    <Box component="span" sx={{ fontWeight: 600, color: 'text.secondary' }}>
                      {formatHotelDate(booking?.check_out_date)}
                    </Box>
                  </Typography>
                )}
                <Typography variant="body2">
                  <Box component="span" sx={{ color: 'var(--hotel-text-secondary)', display: 'inline-block', minWidth: '80px' }}>
                    {t('checkout.duration')}:
                  </Box>
                  <Box component="span" sx={{ fontWeight: 600 }}>
                    {isHourlyBooking ? t('checkout.hourlyStay') : t('checkout.nights', { count: calculateNights() })}
                  </Box>
                </Typography>
              </Grid>
            </Grid>
            </PhoneCollapsibleSection>
            {/* Charges Table */}
            <PhoneCollapsibleSection isPhone={isPhone} title={t('checkout.sections.charges')}>
            <Box sx={{ border: '1px solid var(--hotel-border)', borderRadius: 1, overflow: 'hidden', mb: 3 }}>
              <Box sx={{ bgcolor: 'var(--hotel-primary)', color: 'var(--hotel-on-primary)', p: 1.5 }}>
                <Grid container>
                  <Grid size={8}>
                    <Typography variant="body2" sx={{ fontWeight: 600, textTransform: 'uppercase' }}>
                      {t('common:field.description')}
                    </Typography>
                  </Grid>
                  <Grid sx={{ textAlign: 'right' }} size={4}>
                    <Typography variant="body2" sx={{ fontWeight: 600, textTransform: 'uppercase' }}>{t('common:field.amount')}</Typography>
                  </Grid>
                </Grid>
              </Box>

              <Box sx={{ p: 0 }}>
                {/* Room Charges - Day by Day */}
                {isHourlyBooking ? (
                  <Box sx={{ p: 1.5, borderBottom: '1px solid var(--hotel-border)' }}>
                    <Grid container>
                      <Grid size={8}>
                        <Typography variant="body2">{t('checkout.roomChargesHourly')}</Typography>
                      </Grid>
                      <Grid sx={{ textAlign: 'right' }} size={4}>
                        <Typography variant="body2" sx={{ fontWeight: 600 }}>
                          {formatCurrency(charges.roomCharges)}
                        </Typography>
                      </Grid>
                    </Grid>
                  </Box>
                ) : (
                  <>
                    {/* Edit / Save button row */}
                    {!readOnly && (
                      <Box sx={{ p: 1, px: 1.5, display: 'flex', justifyContent: 'flex-end', borderBottom: '1px solid var(--hotel-border-subtle)' }}>
                        {editingRates ? (
                          <Button
                            size="small"
                            variant="contained"
                            color="primary"
                            startIcon={<CheckIcon />}
                            onClick={handleSaveDailyRates}
                            disabled={savingRates}
                          >
                            {savingRates ? t('common:state.saving') : t('checkout.saveRates')}
                          </Button>
                        ) : (
                          <Button
                            size="small"
                            variant="outlined"
                            startIcon={<EditIcon />}
                            onClick={() => {
                              setRateDrafts({});
                              setEditingRates(true);
                            }}
                          >{t('checkout.editRates')}</Button>
                        )}
                      </Box>
                    )}
                    {(() => {
                      const nights = calculateNights();
                      const taxRate = hotelSettings.service_tax_rate / 100;
                      const taxMultiplier = 1 + taxRate;
                      const checkIn = parseLocalDate(booking.check_in_date);
                      return Array.from({ length: nights }, (_, i) => {
                        const date = addLocalDays(checkIn, i);
                        const dateStr = formatHotelDate(date);
                        const dateKey = formatLocalDate(date);
                        const taxInclusiveRate = editableDailyRates[dateKey] || 0;
                        const dayRate = divideMoney(taxInclusiveRate, taxMultiplier);
                        const dayTax = subtractMoney(taxInclusiveRate, dayRate);
                        return (
                          <React.Fragment key={i}>
                            <Box sx={{ p: 1.5, borderBottom: isPositiveMoney(dayTax) ? 'none' : '1px solid var(--hotel-border)' }}>
                              <Grid container sx={{
                                alignItems: "center"
                              }}>
                                <Grid size={editingRates ? { xs: 12, sm: 5 } : 8}>
                                  <Typography variant="body2">
                                    {t('checkout.roomChargeDay', { date: dateStr })}
                                  </Typography>
                                </Grid>
                                <Grid sx={{ textAlign: 'right' }} size={editingRates ? { xs: 12, sm: 7 } : 4}>
                                  {editingRates ? (
                                    <TextField
                                      size="small"
                                      type="number"
                                      value={rateDrafts[dateKey] ?? String(taxInclusiveRate)}
                                      onChange={(e) => {
                                        const raw = e.target.value;
                                        setRateDrafts(prev => ({ ...prev, [dateKey]: raw }));
                                        const val = raw.trim() === '' ? 0 : toMoneyNumber(raw);
                                        setEditableDailyRates(prev => ({ ...prev, [dateKey]: val }));
                                      }}
                                      sx={{ width: { xs: '100%', sm: 160 }, '& .MuiInputBase-input': { textAlign: 'right', py: 0.5 } }}
                                      slotProps={{
                                        input: {
                                          startAdornment: <InputAdornment position="start">{currencySymbol}</InputAdornment>,
                                        },

                                        htmlInput: { min: 0, step: 0.01 }
                                      }} />
                                  ) : (
                                    <Typography variant="body2" sx={{ fontWeight: 600 }}>
                                      {formatCurrency(dayRate)}
                                    </Typography>
                                  )}
                                </Grid>
                              </Grid>
                            </Box>
                            {isPositiveMoney(dayTax) && (
                              <Box sx={{ p: 1.5, pl: 3, borderBottom: '1px solid var(--hotel-border)', bgcolor: 'var(--hotel-surface-sunken)' }}>
                                <Grid container>
                                  <Grid size={8}>
                                    <Typography variant="body2" sx={{
                                      color: "text.secondary"
                                    }}>
                                      {t('checkout.serviceTaxPct', { rate: hotelSettings.service_tax_rate })}
                                    </Typography>
                                  </Grid>
                                  <Grid sx={{ textAlign: 'right' }} size={4}>
                                    <Typography
                                      variant="body2"
                                      sx={{
                                        color: "text.secondary",
                                        fontWeight: 600
                                      }}>
                                      {formatCurrency(dayTax)}
                                    </Typography>
                                  </Grid>
                                </Grid>
                              </Box>
                            )}
                          </React.Fragment>
                        );
                      });
                    })()}
                  </>
                )}

                {/* Tourism Tax — billed per night */}
                {isPositiveMoney(charges.tourismTax) && (() => {
                  const nights = calculateNights();
                  if (isHourlyBooking || nights <= 0) {
                    return (
                      <Box sx={{ p: 1.5, borderBottom: '1px solid var(--hotel-border)' }}>
                        <Grid container>
                          <Grid size={8}>
                            <Typography variant="body2">{t('checkout.tourismTax')}</Typography>
                          </Grid>
                          <Grid sx={{ textAlign: 'right' }} size={4}>
                            <Typography variant="body2" sx={{ fontWeight: 600 }}>
                              {formatCurrency(charges.tourismTax)}
                            </Typography>
                          </Grid>
                        </Grid>
                      </Box>
                    );
                  }
                  const perNight = divideMoney(charges.tourismTax, nights);
                  const checkIn = parseLocalDate(booking.check_in_date);
                  return Array.from({ length: nights }, (_, i) => {
                    const date = formatLocalDate(addLocalDays(checkIn, i));
                    return (
                      <Box key={`tt-${i}`} sx={{ p: 1.5, borderBottom: '1px solid var(--hotel-border)' }}>
                        <Grid container>
                          <Grid size={8}>
                            <Typography variant="body2">
                              {t('checkout.tourismTaxDay', { date: formatHotelDate(date) })}
                            </Typography>
                          </Grid>
                          <Grid sx={{ textAlign: 'right' }} size={4}>
                            <Typography variant="body2" sx={{ fontWeight: 600 }}>
                              {formatCurrency(perNight)}
                            </Typography>
                          </Grid>
                        </Grid>
                      </Box>
                    );
                  });
                })()}

                {/* Extra Bed */}
                {isPositiveMoney(charges.extraBedCharge) && (
                  <Box sx={{ p: 1.5, borderBottom: '1px solid var(--hotel-border)' }}>
                    <Grid container>
                      <Grid size={8}>
                        <Typography variant="body2">{t('checkout.extraBedCharge')}</Typography>
                      </Grid>
                      <Grid sx={{ textAlign: 'right' }} size={4}>
                        <Typography variant="body2" sx={{ fontWeight: 600 }}>
                          {formatCurrency(charges.extraBedCharge)}
                        </Typography>
                      </Grid>
                      {isPositiveMoney(charges.extraBedServiceTax) && (
                        <>
                          <Grid size={8}>
                            <Typography
                              variant="body2"
                              sx={{
                                color: "text.secondary",
                                pl: 2,
                                fontSize: '0.8rem'
                              }}>
                              {t('checkout.serviceTaxPct', { rate: hotelSettings.service_tax_rate })}
                            </Typography>
                          </Grid>
                          <Grid sx={{ textAlign: 'right' }} size={4}>
                            <Typography variant="body2" sx={{ fontSize: '0.8rem' }}>
                              {formatCurrency(charges.extraBedServiceTax)}
                            </Typography>
                          </Grid>
                        </>
                      )}
                    </Grid>
                  </Box>
                )}



                {isPositiveMoney(charges.complimentaryDeduction) && (
                  <Box sx={{ p: 1.5, borderBottom: '1px solid var(--hotel-border)' }}>
                    <Grid container>
                      <Grid size={8}>
                        <Typography variant="body2" color="success.main">
                          {tOr('checkout.complimentaryDeduction', 'Complimentary Deduction')}
                        </Typography>
                      </Grid>
                      <Grid sx={{ textAlign: 'right' }} size={4}>
                        <Typography variant="body2" color="success.main" sx={{ fontWeight: 600 }}>
                          - {formatCurrency(charges.complimentaryDeduction)}
                        </Typography>
                      </Grid>
                    </Grid>
                  </Box>
                )}

                {isPositiveMoney(charges.discountAmount) && (
                  <Box sx={{ p: 1.5, borderBottom: '1px solid var(--hotel-border)' }}>
                    <Grid container>
                      <Grid size={8}>
                        <Typography variant="body2" color="success.main">
                          {tOr('checkout.discountDeduction', 'Discount')}
                        </Typography>
                      </Grid>
                      <Grid sx={{ textAlign: 'right' }} size={4}>
                        <Typography variant="body2" color="success.main" sx={{ fontWeight: 600 }}>
                          - {formatCurrency(charges.discountAmount)}
                        </Typography>
                      </Grid>
                    </Grid>
                  </Box>
                )}

                {/* Grand Total */}
                <Box sx={{ p: 2, bgcolor: 'var(--hotel-surface-sunken)', borderTop: '3px double var(--hotel-primary)' }}>
                  <Grid container>
                    <Grid size={8}>
                      <Typography variant="h6" sx={{ fontWeight: 700 }}>
                        {displayTotal >= 0 ? t('ledger.invoice.totalDue') : t('checkout.totalRefund')}
                      </Typography>
                    </Grid>
                    <Grid sx={{ textAlign: 'right' }} size={4}>
                      <Typography variant="h5" sx={{ fontWeight: 700, color: 'var(--hotel-primary-text)' }}>
                        {formatCurrency(Math.abs(displayTotal))}
                      </Typography>
                    </Grid>
                  </Grid>
                </Box>
              </Box>
            </Box>
            </PhoneCollapsibleSection>
            {booking && (
              <PhoneCollapsibleSection isPhone={isPhone} title={t('bookings:folioExtras.title')}>
                <BookingFolioServicesSection
                  bookingId={booking.id}
                  defaultWindow={isCompanyBilling ? 'company' : 'guest'}
                  canEdit={!readOnly && !isLedgerView && !['voided', 'comp_void', 'no_show'].includes(booking.status)}
                  onChanged={invalidateInvoiceState}
                  compact={false}
                />
              </PhoneCollapsibleSection>
            )}
            {/* Deposit status card — guided refund/forfeit/cancel workflow. */}
            <PhoneCollapsibleSection isPhone={isPhone} title={t('checkout.sections.depositAdjustments')} collapseOnPhone={depositResolution.status !== 'pending'}>
              <DepositSection
                resolution={depositResolution}
                busy={{
                  refunding: refundingDeposit,
                  forfeiting: forfeitingDeposit,
                  cancelling: cancellingDeposit,
                  reverting: revertingRefund,
                  restoring: restoringDeposit,
                }}
                can={{
                  refund: canRefundOrForfeitDeposit,
                  forfeit: canRefundOrForfeitDeposit,
                  cancel: canCancelDeposit,
                  revertRefund: canRevertDepositRefund,
                  restore: canRestoreDeposit,
                }}
                readOnly={readOnly}
                noDepositLabel={booking?.company_id ? t('deposit.cityLedgerNa') : undefined}
                hotelSettings={hotelSettings}
                refundMethodLocked={isSettlementLocked(getSettlementLock(booking))}
                onRefund={handleRefundDeposit}
                onForfeit={handleForfeitDeposit}
                onCancel={handleCancelDeposit}
                onRevertRefund={handleRevertDepositRefund}
                onRestore={handleRestoreDeposit}
              />
            </PhoneCollapsibleSection>
            {/* The old "Payment Required" alert folded into the readiness
                strip at the end of the preview — it lists every blocker. */}
            {/* Payments Section */}
            <PhoneCollapsibleSection
              isPhone={isPhone}
              title={t('checkout.sections.payments')}
              actions={canShowPaymentAction ? (
                <Button
                  size="small"
                  variant="outlined"
                  onClick={() => setShowPaymentForm(!showPaymentForm)}
                  startIcon={showPaymentForm ? <CloseIcon /> : <AddIcon />}
                >
                  {showPaymentForm
                    ? t('common:actions.cancel')
                    : (isGroupRoomCharge ? t('checkout.groupPay.button') : t('ledger.payment.record'))}
                </Button>
              ) : undefined}
            >
            <Box sx={{ border: '1px solid var(--hotel-border)', borderRadius: 1, overflow: 'hidden', mb: 3 }}>
              {/* Green banner is the desktop section header; on phone the
                  CollapsibleSection header (with the same Record Payment
                  button in `actions`) replaces it. */}
              <Box sx={{ bgcolor: 'var(--hotel-success)', color: 'var(--hotel-on-primary)', p: 1.5, display: { xs: 'none', sm: 'flex' }, alignItems: 'center', justifyContent: 'space-between' }}>
                <Typography variant="body2" sx={{ fontWeight: 600, textTransform: 'uppercase' }}>
                  <PaymentIcon sx={{ fontSize: 16, mr: 0.5, verticalAlign: 'text-bottom' }} />{t('checkout.sections.payments')}</Typography>
                {canShowPaymentAction && (
                  <Button
                    size="small"
                    variant="outlined"
                    onClick={() => setShowPaymentForm(!showPaymentForm)}
                    startIcon={showPaymentForm ? <CloseIcon /> : <AddIcon />}
                    sx={{ color: 'var(--hotel-on-primary)', borderColor: 'var(--hotel-on-primary)', fontSize: '0.75rem', py: 0.25, '&:hover': { borderColor: 'var(--hotel-on-primary)', bgcolor: 'color-mix(in srgb, var(--hotel-on-primary) 12%, transparent)' } }}
                  >
                    {showPaymentForm
                      ? t('common:actions.cancel')
                      : (isGroupRoomCharge ? t('checkout.groupPay.button') : t('ledger.payment.record'))}
                  </Button>
                )}
              </Box>

              {!readOnly && paymentsLoadError && (
                <Alert
                  severity="error"
                  sx={{ m: 1.5 }}
                  action={(
                    <Button size="small" color="inherit" onClick={() => void reloadPayments()}>
                      {t('common:actions.retry')}
                    </Button>
                  )}
                >
                  {t('checkout.errors.loadPayments')}
                </Alert>
              )}

              {!readOnly && isGroupRoomCharge && canRecordGroupPayment && (hasGroupPaymentDue || groupQuery.isError) && (
                groupQuery.isError ? (
                  <Alert
                    severity="error"
                    sx={{ m: 1.5 }}
                    action={(
                      <Button size="small" color="inherit" onClick={() => void groupQuery.refetch()}>
                        {t('common:actions.retry')}
                      </Button>
                    )}
                  >
                    {t('checkout.groupPay.loadError')}
                  </Alert>
                ) : groupClaimOpen ? (
                  <Alert severity="warning" sx={{ m: 1.5 }}>
                    {t('checkout.groupPay.pendingClaim')}
                  </Alert>
                ) : editingRates ? (
                  <Alert severity="warning" sx={{ m: 1.5 }}>
                    {t('checkout.groupPay.saveRatesFirst')}
                  </Alert>
                ) : hasAuthoritativeGroupBalance && unpaidGroupRooms.length > 1 ? (
                  <Alert severity="info" sx={{ m: 1.5 }}>
                    <Typography variant="body2">
                      {t('checkout.groupPay.multiRoomNotice', {
                        groupNumber: groupNumberDisplay,
                        count: unpaidGroupRooms.length,
                        amount: formatCurrency(groupRemainingBalance),
                      })}
                    </Typography>
                    <Typography variant="caption" component="div" sx={{ mt: 0.5, color: 'text.secondary' }}>
                      {unpaidGroupRooms
                        .map((room) => {
                          const label = room.room_number
                            ? t('bookings:details.roomNumber', { number: room.room_number })
                            : room.booking_number;
                          return room.balance_due != null
                            ? `${label} (${formatCurrency(toMoneyNumber(room.balance_due))})`
                            : label;
                        })
                        .join(' · ')}
                    </Typography>
                  </Alert>
                ) : hasAuthoritativeGroupBalance ? (
                  <Alert severity="info" sx={{ m: 1.5 }}>
                    {t('checkout.groupPay.singleUnpaidNotice', {
                      groupNumber: groupNumberDisplay,
                      amount: formatCurrency(groupRemainingBalance),
                    })}
                  </Alert>
                ) : null
              )}

              {/* Existing Payments List */}
              {completedPayments.length > 0 && (
                <Box sx={{ p: 0 }}>
                  {completedPayments.map((p, idx) => (
                    <Box key={p.id || idx} sx={{ p: 1.5, borderBottom: '1px solid var(--hotel-border-subtle)' }}>
                      {editingPayment?.id === p.id ? (
                        // Edit form inline
                        (<Box>
                          <Grid container spacing={1} sx={{ mb: 1 }}>
                            <Grid size={{ xs: 12, sm: 4 }}>
                              <TextField
                                label={t('common:field.amount')}
                                type="number"
                                size="small"
                                fullWidth
                                value={editAmount || ''}
                                onChange={(e) => setEditAmount(toMoneyNumber(e.target.value))}
                                slotProps={{
                                  input: {
                                    startAdornment: <InputAdornment position="start">{currencySymbol}</InputAdornment>,
                                  }
                                }}
                              />
                            </Grid>
                            <Grid size={{ xs: 12, sm: 4 }}>
                              <FormControl fullWidth size="small">
                                <InputLabel>{t('checkout.field.method')}</InputLabel>
                                <Select
                                  value={editMethod}
                                  label={t('checkout.field.method')}
                                  onChange={(e) => setEditMethod(e.target.value)}
                                >
                                  {(editMethod && !hotelSettings.payment_methods.includes(editMethod)
                                    ? [editMethod, ...hotelSettings.payment_methods]
                                    : hotelSettings.payment_methods
                                  ).map((method) => (
                                    <MenuItem key={method} value={method}>{method}</MenuItem>
                                  ))}
                                </Select>
                              </FormControl>
                            </Grid>
                            <Grid size={{ xs: 12, sm: 4 }}>
                              <TextField
                                label={t('ledger.payment.date')}
                                type="date"
                                size="small"
                                fullWidth
                                value={editDate}
                                onChange={(e) => setEditDate(e.target.value)}
                                disabled={!isLedgerView}
                                slotProps={{
                                  inputLabel: { shrink: true }
                                }}
                              />
                            </Grid>
                            <Grid size={{ xs: 12, sm: 6 }}>
                              <TextField
                                label={t('checkout.field.reference')}
                                size="small"
                                fullWidth
                                value={editReference}
                                onChange={(e) => setEditReference(e.target.value)}
                              />
                            </Grid>
                            <Grid size={{ xs: 12, sm: 6 }}>
                              <TextField
                                label={t('common:field.notes')}
                                size="small"
                                fullWidth
                                value={editNotes}
                                onChange={(e) => setEditNotes(e.target.value)}
                              />
                            </Grid>
                            {(() => {
                              const amountChanged = compareMoney(editAmount, p.total_amount) !== 0;
                              const methodChanged =
                                editMethod.trim().toLowerCase() !== (p.payment_method || '').trim().toLowerCase();
                              if (isLedgerView || (!amountChanged && !methodChanged)) return null;
                              const reasonLabel = amountChanged && methodChanged
                                ? t('checkout.paymentChangeReason')
                                : methodChanged
                                  ? t('checkout.methodChangeReason')
                                  : t('checkout.amountChangeReason');
                              const reasonHelp = amountChanged && methodChanged
                                ? t('checkout.postedPaymentReasonHelp')
                                : methodChanged
                                  ? t('checkout.postedMethodReasonHelp')
                                  : t('checkout.postedAmountReasonHelp');
                              return (
                                <Grid size={12}>
                                  <TextField
                                    label={reasonLabel}
                                    size="small"
                                    fullWidth
                                    required
                                    value={editAmountReason}
                                    onChange={(e) => setEditAmountReason(e.target.value)}
                                    error={editAmountReason.trim().length > 0 && !isValidStaffReason(editAmountReason)}
                                    helperText={
                                      editAmountReason.trim().length > 0 && !isValidStaffReason(editAmountReason)
                                        ? t('reason.tooShort', { min: 3 })
                                        : reasonHelp
                                    }
                                  />
                                </Grid>
                              );
                            })()}
                          </Grid>
                          {!isLedgerView && (
                            <Typography variant="caption" sx={{ display: 'block', mb: 1, color: 'text.secondary' }}>
                              {t('checkout.postedMethodDateLocked')}
                            </Typography>
                          )}
                          <Box sx={{ display: 'flex', gap: 1, justifyContent: 'flex-end' }}>
                            <Button
                              size="small"
                              onClick={handleCancelEdit}
                              disabled={updatingPayment}
                            >{t('common:actions.cancel')}</Button>
                            <Button
                              size="small"
                              variant="contained"
                              onClick={handleUpdatePayment}
                              disabled={
                                updatingPayment
                                || !isPositiveMoney(editAmount)
                                || (
                                  !isLedgerView
                                  && (
                                    compareMoney(editAmount, p.total_amount) !== 0
                                    || editMethod.trim().toLowerCase() !== (p.payment_method || '').trim().toLowerCase()
                                  )
                                  && !isValidStaffReason(editAmountReason)
                                )
                              }
                            >
                              {updatingPayment ? t('common:state.saving') : t('common:actions.save')}
                            </Button>
                          </Box>
                        </Box>)
                      ) : (
                        // Normal display
                        (<Grid container spacing={{ xs: 0.75, sm: 1 }} sx={{
                        alignItems: "center"
                      }}>
                          <Grid size={{ xs: 7, sm: 4 }}>
                            <Typography variant="body2">
                              {formatStatusLabel(p.payment_method, '')}
                            </Typography>
                            <Typography variant="caption" sx={{
                              color: "text.secondary"
                            }}>
                              {formatPaymentDateTime(p)}
                            </Typography>
                            {p.approved_by_name && (
                              <Typography
                                variant="caption"
                                data-testid="payment-approved-by"
                                sx={{ color: "text.secondary", display: 'block' }}
                              >
                                {t('checkout.approvedBy', {
                                  name: p.approved_by_name,
                                  at: p.approved_at ? formatHotelDateTime(p.approved_at) : '—',
                                })}
                              </Typography>
                            )}
                            {(p.date_adjusted_from || p.date_adjusted_notes) && (
                              <Typography
                                variant="caption"
                                data-testid="payment-date-adjusted"
                                sx={{ color: "text.secondary", display: 'block' }}
                              >
                                {t('checkout.dateAdjustedBy', {
                                  from: p.date_adjusted_from ? formatHotelDate(p.date_adjusted_from) : '—',
                                  name: p.date_adjusted_by_name || '—',
                                  notes: p.date_adjusted_notes || '',
                                })}
                              </Typography>
                            )}
                          </Grid>
                          <Grid sx={{ textAlign: 'right', order: { xs: 2, sm: 3 } }} size={{ xs: 5, sm: 3 }}>
                            <Typography variant="body2" sx={{ fontWeight: 600, color: 'var(--hotel-success)' }}>
                              {formatCurrency(toMoneyNumber(p.total_amount))}
                            </Typography>
                          </Grid>
                          <Grid sx={{ order: { xs: 3, sm: 2 } }} size={{ xs: 8, sm: 3 }}>
                            <Typography variant="caption" sx={{
                              color: "text.secondary"
                            }}>
                              {p.transaction_reference || p.notes || ''}
                            </Typography>
                          </Grid>
                          <Grid sx={{ textAlign: 'right', order: { xs: 4, sm: 4 } }} size={{ xs: 4, sm: 2 }}>
                            {(!readOnly || canAdjustPaymentDate) && (<Box sx={{ display: 'flex', justifyContent: 'flex-end', gap: 0.5 }}>
                              {canAdjustPaymentDate && (
                                <Button
                                  size="small"
                                  sx={{ minWidth: 'auto', p: 0.5 }}
                                  onClick={() => setDateAdjustPayment(p)}
                                  disabled={deletingPaymentId === p.id || (!!editingPayment && editingPayment.id !== p.id)}
                                  aria-label={t('checkout.adjustDate.action')}
                                  title={t('checkout.adjustDate.action')}
                                >
                                  <EditCalendarIcon fontSize="small" />
                                </Button>
                              )}
                              {!readOnly && (
                                <Button
                                  size="small"
                                  sx={{ minWidth: 'auto', p: 0.5 }}
                                  onClick={() => handleStartEdit(p)}
                                  disabled={deletingPaymentId === p.id || (!!editingPayment && editingPayment.id !== p.id)}
                                  aria-label={t('checkout.editPayment')}
                                >
                                  <EditIcon fontSize="small" />
                                </Button>
                              )}
                              {!readOnly && canVoidPayment(p) && (
                                <Button
                                  size="small"
                                  color="error"
                                  sx={{ minWidth: 'auto', p: 0.5 }}
                                  onClick={() => handleVoidPaymentClick(p)}
                                  disabled={deletingPaymentId === p.id || (!!editingPayment && editingPayment.id !== p.id)}
                                  aria-label={isLedgerView ? t('ledger.confirm.deletePayment.confirmText') : t('checkout.voidPayment')}
                                  title={isLedgerView ? t('ledger.confirm.deletePayment.confirmText') : t('checkout.voidPayment')}
                                >
                                  {deletingPaymentId === p.id ? (
                                    <CircularProgress size={16} />
                                  ) : isLedgerView ? (
                                    <DeleteIcon fontSize="small" />
                                  ) : (
                                    <VoidIcon fontSize="small" />
                                  )}
                                </Button>
                              )}
                            </Box>)}
                          </Grid>
                        </Grid>)
                      )}
                    </Box>
                  ))}
                </Box>
              )}

              {/* Deposit-type rows are held collateral / forfeited income, not
                  bill settlement — grouped separately with a method-only Edit
                  (a wrong tender is the only honest correction now that
                  in-house deposit voids are guarded) and still no Delete:
                  they resolve via refund or forfeit, never by voiding the
                  row here. */}
              {depositPayments.length > 0 && (
                <Box sx={{ p: 0 }}>
                  <Box sx={{ px: 1.5, py: 0.75, bgcolor: 'var(--hotel-surface-sunken)', borderBottom: '1px solid var(--hotel-border-subtle)' }}>
                    <Typography variant="caption" sx={{ fontWeight: 600, color: 'text.secondary', textTransform: 'uppercase', letterSpacing: 0.5 }}>{t('deposit.collateralNote')}</Typography>
                  </Box>
                  {depositPayments.map((p, idx) => {
                    const forfeited = (p.payment_type || '').toLowerCase() === 'deposit_forfeited';
                    return (
                      <Box key={p.id || idx} sx={{ p: 1.5, borderBottom: '1px solid var(--hotel-border-subtle)', bgcolor: 'var(--hotel-surface-sunken)' }}>
                        {editingPayment?.id === p.id ? (
                          // Method-only edit form — amount/date/reference are
                          // immutable on a posted deposit row (the backend
                          // rejects them), so the row swaps to just the tender
                          // Select plus Save/Cancel.
                          (<Box>
                            <Grid container spacing={1} sx={{ mb: 1 }}>
                              <Grid size={{ xs: 12, sm: 5 }}>
                                <FormControl fullWidth size="small">
                                  <InputLabel>{t('checkout.field.method')}</InputLabel>
                                  <Select
                                    value={editMethod}
                                    label={t('checkout.field.method')}
                                    onChange={(e) => setEditMethod(e.target.value)}
                                  >
                                    {hotelSettings.payment_methods.map((method) => (
                                      <MenuItem key={method} value={method}>{method}</MenuItem>
                                    ))}
                                  </Select>
                                </FormControl>
                              </Grid>
                            </Grid>
                            <Box sx={{ display: 'flex', gap: 1, justifyContent: 'flex-end' }}>
                              <Button
                                size="small"
                                onClick={handleCancelEdit}
                                disabled={updatingPayment}
                              >{t('common:actions.cancel')}</Button>
                              <Button
                                size="small"
                                variant="contained"
                                onClick={handleUpdatePayment}
                                disabled={updatingPayment}
                              >
                                {updatingPayment ? t('common:state.saving') : t('common:actions.save')}
                              </Button>
                            </Box>
                          </Box>)
                        ) : (
                          <Grid container spacing={{ xs: 0.75, sm: 1 }} sx={{
                            alignItems: "center"
                          }}>
                            <Grid size={{ xs: 7, sm: 4 }}>
                              <Typography variant="body2">
                                {formatStatusLabel(p.payment_method, '')}
                              </Typography>
                              <Typography variant="caption" sx={{
                                color: "text.secondary"
                              }}>
                                {formatPaymentDateTime(p)}
                              </Typography>
                            </Grid>
                            <Grid sx={{ textAlign: 'right', order: { xs: 2, sm: 3 } }} size={{ xs: 5, sm: 2 }}>
                              <Typography variant="body2" sx={{ fontWeight: 600, color: 'var(--hotel-orange)' }}>
                                {formatCurrency(toMoneyNumber(p.total_amount))}
                              </Typography>
                            </Grid>
                            <Grid sx={{ order: { xs: 3, sm: 2 } }} size={{ xs: 9, sm: 5 }}>
                              <Chip
                                label={forfeited ? t('deposit.chipForfeited') : t('deposit.chipHeld')}
                                size="small"
                                color={forfeited ? 'warning' : 'info'}
                                sx={{ height: 20, fontSize: '0.7rem' }}
                              />
                              {(p.transaction_reference || p.notes) && (
                                <Typography variant="caption" sx={{
                                  color: "text.secondary",
                                  display: 'block'
                                }}>
                                  {p.transaction_reference || p.notes}
                                </Typography>
                              )}
                            </Grid>
                            <Grid sx={{ textAlign: 'right', order: { xs: 4, sm: 4 } }} size={{ xs: 3, sm: 1 }}>
                              {!readOnly && (<Button
                                size="small"
                                sx={{ minWidth: 'auto', p: 0.5 }}
                                onClick={() => handleStartEdit(p)}
                                disabled={deletingPaymentId === p.id || (!!editingPayment && editingPayment.id !== p.id)}
                                aria-label={t('deposit.editMethod')}
                              >
                                <EditIcon fontSize="small" />
                              </Button>)}
                            </Grid>
                          </Grid>
                        )}
                      </Box>
                    );
                  })}
                </Box>
              )}

              {/* Refund records — immutable (the backend rejects edits and
                  voids of them); a mistaken refund is corrected with
                  "Revert refund" on the deposit strip, which needs a reason. */}
              {refundedPayments.length > 0 && (
                <Box sx={{ p: 0 }}>
                  {refundedPayments.map((p, idx) => (
                    <Box key={p.id || idx} sx={{ p: 1.5, borderBottom: '1px solid var(--hotel-border-subtle)', bgcolor: 'var(--hotel-success-bg)' }}>
                      <Grid container spacing={{ xs: 0.75, sm: 1 }} sx={{
                        alignItems: "center"
                      }}>
                        <Grid size={{ xs: 7, sm: 5 }}>
                          <Typography variant="body2" sx={{ color: 'var(--hotel-success)' }}>
                            {t('deposit.refundLine', { method: formatStatusLabel(p.payment_method, '') })}
                          </Typography>
                          <Typography variant="caption" sx={{
                            color: "text.secondary"
                          }}>
                            {formatPaymentDateTime(p)}
                          </Typography>
                        </Grid>
                        <Grid sx={{ textAlign: 'right', order: { xs: 2, sm: 3 } }} size={{ xs: 5, sm: 3 }}>
                          <Typography variant="body2" sx={{ fontWeight: 600, color: 'var(--hotel-success)' }}>
                            -{formatCurrency(toMoneyNumber(p.total_amount))}
                          </Typography>
                        </Grid>
                        <Grid sx={{ order: { xs: 3, sm: 2 } }} size={{ xs: 12, sm: 2 }}>
                          <Chip label={t('deposit.chipRefunded')} size="small" color="success" sx={{ height: 20, fontSize: '0.7rem' }} />
                        </Grid>
                        <Grid sx={{ display: { xs: 'none', sm: 'block' }, order: 4 }} size={{ xs: 12, sm: 2 }} />
                      </Grid>
                    </Box>
                  ))}
                </Box>
              )}

              {/* Voided rows — kept as a record, shown struck through with
                  who voided them, when and why; never counted in a total. */}
              {voidedPayments.length > 0 && (
                <Box sx={{ p: 0 }} data-testid="voided-payments">
                  <Box sx={{ px: 1.5, py: 0.75, bgcolor: 'var(--hotel-surface-sunken)', borderBottom: '1px solid var(--hotel-border-subtle)' }}>
                    <Typography variant="caption" sx={{ fontWeight: 600, color: 'text.secondary', textTransform: 'uppercase', letterSpacing: 0.5 }}>{t('checkout.voided.heading')}</Typography>
                  </Box>
                  {voidedPayments.map((p, idx) => (
                    <Box key={p.id || idx} sx={{ p: 1.5, borderBottom: '1px solid var(--hotel-border-subtle)', opacity: 0.75 }}>
                      <Grid container spacing={{ xs: 0.75, sm: 1 }} sx={{ alignItems: 'center' }}>
                        <Grid size={{ xs: 7, sm: 4 }}>
                          <Typography variant="body2" sx={{ textDecoration: 'line-through' }}>
                            {formatStatusLabel(p.payment_method, '')}
                          </Typography>
                          <Typography variant="caption" sx={{ color: 'text.secondary' }}>
                            {formatPaymentDateTime(p)}
                          </Typography>
                        </Grid>
                        <Grid sx={{ textAlign: 'right', order: { xs: 2, sm: 3 } }} size={{ xs: 5, sm: 2 }}>
                          <Typography variant="body2" sx={{ fontWeight: 600, color: 'text.secondary', textDecoration: 'line-through' }}>
                            {formatCurrency(toMoneyNumber(p.total_amount))}
                          </Typography>
                        </Grid>
                        <Grid sx={{ order: { xs: 3, sm: 2 } }} size={{ xs: 12, sm: 6 }}>
                          <Chip label={t('checkout.voided.chip')} size="small" sx={{ height: 20, fontSize: '0.7rem' }} />
                          <Typography variant="caption" sx={{ color: 'text.secondary', display: 'block' }}>
                            {p.void_reason
                              ? t('checkout.voided.reason', { reason: p.void_reason })
                              : t('checkout.voided.noReason')}
                          </Typography>
                          {(p.voided_by_name || p.voided_at) && (
                            <Typography variant="caption" sx={{ color: 'text.secondary', display: 'block' }}>
                              {t('checkout.voided.by', {
                                name: p.voided_by_name || '—',
                                at: p.voided_at ? formatHotelDateTime(p.voided_at) : '—',
                              })}
                            </Typography>
                          )}
                          {p.void_reversal_date && (
                            <Typography variant="caption" sx={{ color: 'text.secondary', display: 'block' }}>
                              {t('checkout.voided.reversal', { date: formatHotelDate(p.void_reversal_date) })}
                            </Typography>
                          )}
                        </Grid>
                      </Grid>
                    </Box>
                  ))}
                </Box>
              )}

              {/* `payments` retains void rows (restorable deposits count them),
                  so the empty state keys off the displayed groups instead. */}
              {completedPayments.length + refundedPayments.length === 0 && (
                <Box sx={{ p: 2, textAlign: 'center' }}>
                  <Typography variant="body2" sx={{
                    color: "text.secondary"
                  }}>{t('checkout.paymentsEmpty')}</Typography>
                </Box>
              )}

              {/* Record Payment Form — locked once fully paid (no outstanding
                  balance) and while a payment row is being edited. */}
              <Collapse in={showPaymentForm && canShowPaymentAction && (!isGroupRoomCharge || hasAuthoritativeGroupBalance)}>
                <Box sx={{ p: 2, bgcolor: 'var(--hotel-surface-sunken)', borderTop: '1px solid var(--hotel-border)' }}>
                  {isGroupRoomCharge ? (
                    <Grid container spacing={2}>
                      <Grid size={{ xs: 12, sm: 6 }}>
                        <TextField
                          label={t('common:field.amount')}
                          size="small"
                          fullWidth
                          disabled
                          value={groupRemainingBalance.toFixed(2)}
                          helperText={t('checkout.groupPay.amountFixedHint')}
                          slotProps={{
                            input: {
                              startAdornment: <InputAdornment position="start">{currencySymbol}</InputAdornment>,
                            }
                          }}
                        />
                      </Grid>
                      <Grid size={{ xs: 12, sm: 6 }}>
                        <RoomPaymentMethodSelect
                          booking={booking}
                          paymentMethods={groupPaymentMethods}
                          value={paymentMethod}
                          onChange={setPaymentMethod}
                          label={t('checkout.field.method')}
                          size="small"
                          channelPaid={roomChannelPaid}
                        />
                      </Grid>
                      <Grid size={{ xs: 12, sm: 6 }}>
                        <TextField
                          label={t('checkout.field.referenceOptional')}
                          size="small"
                          fullWidth
                          value={paymentReference}
                          onChange={(e) => setPaymentReference(e.target.value)}
                        />
                      </Grid>
                      <Grid size={{ xs: 12, sm: 6 }}>
                        <TextField
                          label={t('checkout.field.notesOptional')}
                          size="small"
                          fullWidth
                          value={paymentNotes}
                          onChange={(e) => setPaymentNotes(e.target.value)}
                        />
                      </Grid>
                      <Grid sx={{ textAlign: 'right' }} size={12}>
                        <Button
                          variant="contained"
                          size="small"
                          onClick={handleRecordPayment}
                          disabled={
                            recordingPayment
                            || !hasAuthoritativeGroupBalance
                            || groupQuery.isFetching
                            || groupClaimOpen
                            || editingRates
                            || savingRates
                            || !isPositiveMoney(groupRemainingBalance)
                            || !paymentMethod.trim()
                            || !roomMethodAllowed
                            || paymentsLoadError
                          }
                          startIcon={recordingPayment ? <CircularProgress size={14} /> : <PaymentIcon />}
                        >
                          {recordingPayment
                            ? t('common:state.recording')
                            : t('checkout.groupPay.submit', { amount: formatCurrency(groupRemainingBalance) })}
                        </Button>
                      </Grid>
                    </Grid>
                  ) : (
                    <Grid container spacing={2}>
                      <Grid size={{ xs: 12, sm: 4 }}>
                        <TextField
                          label={t('common:field.amount')}
                          type="number"
                          size="small"
                          fullWidth
                          value={paymentAmount || ''}
                          onChange={(e) => setPaymentAmount(toMoneyNumber(e.target.value))}
                          slotProps={{
                            input: {
                              startAdornment: <InputAdornment position="start">{currencySymbol}</InputAdornment>,
                            }
                          }}
                        />
                      </Grid>
                      <Grid size={{ xs: 12, sm: 4 }}>
                        {isLedgerView ? (
                          <FormControl fullWidth size="small">
                            <InputLabel>{t('checkout.field.method')}</InputLabel>
                            <Select
                              value={paymentMethod}
                              label={t('checkout.field.method')}
                              onChange={(e) => setPaymentMethod(e.target.value)}
                            >
                              {hotelSettings.payment_methods.map((method) => (
                                <MenuItem key={method} value={method}>{method}</MenuItem>
                              ))}
                            </Select>
                          </FormControl>
                        ) : (
                          <RoomPaymentMethodSelect
                            booking={booking}
                            paymentMethods={hotelSettings.payment_methods}
                            value={paymentMethod}
                            onChange={setPaymentMethod}
                            label={t('checkout.field.method')}
                            size="small"
                            channelPaid={roomChannelPaid}
                          />
                        )}
                      </Grid>
                      <Grid size={{ xs: 12, sm: 4 }}>
                        <TextField
                          label={t('ledger.payment.date')}
                          type="date"
                          size="small"
                          fullWidth
                          value={paymentDate}
                          onChange={(e) => setPaymentDate(e.target.value)}
                          slotProps={{
                            inputLabel: { shrink: true }
                          }}
                        />
                      </Grid>
                      <Grid size={{ xs: 12, sm: 6 }}>
                        <TextField
                          label={t('checkout.field.referenceOptional')}
                          size="small"
                          fullWidth
                          value={paymentReference}
                          onChange={(e) => setPaymentReference(e.target.value)}
                        />
                      </Grid>
                      <Grid size={{ xs: 12, sm: 6 }}>
                        <TextField
                          label={t('checkout.field.notesOptional')}
                          size="small"
                          fullWidth
                          value={paymentNotes}
                          onChange={(e) => setPaymentNotes(e.target.value)}
                        />
                      </Grid>
                      <Grid sx={{ textAlign: 'right' }} size={12}>
                        <Button
                          variant="contained"
                          size="small"
                          onClick={handleRecordPayment}
                          disabled={recordingPayment || editingRates || savingRates || paymentsLoadError || !isPositiveMoney(paymentAmount) || isGreaterMoney(paymentAmount, balanceDue) || !roomMethodAllowed}
                          startIcon={recordingPayment ? <CircularProgress size={14} /> : <PaymentIcon />}
                        >
                          {recordingPayment ? t('common:state.recording') : t('ledger.payment.record')}
                        </Button>
                      </Grid>
                    </Grid>
                  )}
                </Box>
              </Collapse>

              {/* Bill balance — explicit state wording; a held deposit owed
                  back to the guest is not "overpayment". */}
              <Box sx={{ p: 1.5, bgcolor: hasBalanceDue ? 'var(--hotel-warning-bg)' : 'var(--hotel-success-bg)', borderTop: '2px solid var(--hotel-border)' }}>
                <Typography variant="body2" sx={{ fontWeight: 600, color: hasBalanceDue ? 'var(--hotel-orange)' : 'var(--hotel-success)' }}>
                  {t('checkout.billBalance', { amount: formatCurrency(Math.abs(balanceDue)), state: billBalanceLabel })}
                </Typography>
              </Box>
            </Box>
            </PhoneCollapsibleSection>
            {/* Checkout readiness — on phone placed at top for immediate visibility, on desktop below summary. */}
            {!isPhone && readinessStrip}
          </PaperIsland>)
        ) : (
          // STEP 3: Confirmation Summary (After Review)
          (<Box sx={{ display: 'flex', flexDirection: 'column', gap: 3 }}>
            {error && (
              <Alert severity="error" onClose={() => setError(null)}>
                {error}
              </Alert>
            )}
            {/* Company Billing Indicator */}
            {booking.company_id && booking.company_name && (
              <Alert
                severity="warning"
                icon={<BusinessIcon />}
              >
                <Typography variant="body2" sx={{
                  fontWeight: 600
                }}>
                  {t('checkout.companyBilling', { name: booking.company_name })}
                </Typography>
                <Typography variant="caption">
                  {t('checkout.companyBillingNote')}
                </Typography>
              </Alert>
            )}
            {/* Guest Information */}
            <Paper elevation={0} sx={{ p: 2, bgcolor: 'var(--hotel-surface-sunken)', borderRadius: 2 }}>
              <Typography variant="subtitle2" gutterBottom sx={{ fontWeight: 600 }}>{t('checkout.guestInfo')}</Typography>
              <Grid container spacing={1}>
                <Grid size={6}>
                  <Typography variant="body2" sx={{
                    color: "text.secondary"
                  }}>
                    {t('checkout.field.guestName')}:
                  </Typography>
                </Grid>
                <Grid size={6}>
                  <Typography variant="body2" sx={{ fontWeight: 600 }}>
                    {booking.guest_name}
                  </Typography>
                </Grid>
                <Grid size={6}>
                  <Typography variant="body2" sx={{
                    color: "text.secondary"
                  }}>
                    {t('ledger.field.room')}:
                  </Typography>
                </Grid>
                <Grid size={6}>
                  <Typography variant="body2" sx={{ fontWeight: 600 }}>
                    {booking.room_number} - {booking.room_type}
                  </Typography>
                </Grid>
                <Grid size={6}>
                  <Typography variant="body2" sx={{
                    color: "text.secondary"
                  }}>
                    {t('checkout.checkIn')}:
                  </Typography>
                </Grid>
                <Grid size={6}>
                  <Typography variant="body2" sx={{ fontWeight: 600 }}>
                    {formatHotelDateTime(booking.check_in_date)}
                  </Typography>
                </Grid>
                <Grid size={6}>
                  <Typography variant="body2" sx={{
                    color: "text.secondary"
                  }}>
                    {t('checkout.checkOut')}:
                  </Typography>
                </Grid>
                <Grid size={6}>
                  <Typography variant="body2" component="div" sx={{ fontWeight: 600 }}>
                    {formatHotelDateTime(getActualCheckoutDate())}
                    {isEarlyCheckout() && (
                      <Chip label={t('checkout.early')} size="small" color="info" sx={{ ml: 1, height: 18, fontSize: '0.7rem' }} />
                    )}
                    {isLateCheckout() && (
                      <Chip label={t('checkout.late')} size="small" color="warning" sx={{ ml: 1, height: 18, fontSize: '0.7rem' }} />
                    )}
                  </Typography>
                </Grid>
                {getCheckoutVariance() && (
                  <>
                    <Grid size={6}>
                      <Typography variant="body2" sx={{
                        color: "text.secondary"
                      }}>
                        {t('checkout.scheduled')}:
                      </Typography>
                    </Grid>
                    <Grid size={6}>
                      <Typography variant="body2" sx={{ fontWeight: 600, color: 'text.secondary' }}>
                        {formatHotelDate(booking.check_out_date)}
                      </Typography>
                    </Grid>
                  </>
                )}
                <Grid size={6}>
                  <Typography variant="body2" sx={{
                    color: "text.secondary"
                  }}>
                    {t('checkout.duration')}:
                  </Typography>
                </Grid>
                <Grid size={6}>
                  <Typography variant="body2" sx={{ fontWeight: 600 }}>
                    {t('checkout.nights', { count: calculateNights() })}
                  </Typography>
                </Grid>
              </Grid>
            </Paper>
            {/* Charges Breakdown */}
            <Paper elevation={0} sx={{ p: 2, bgcolor: 'primary.50', borderRadius: 2 }}>
              <Typography variant="subtitle2" gutterBottom sx={{ fontWeight: 600 }}>{t('checkout.chargesBreakdown')}</Typography>
              <Grid container spacing={1}>
                {/* Room Charges */}
                <Grid size={8}>
                  <Typography variant="body2" sx={{
                    color: "text.secondary"
                  }}>
                    {t('checkout.roomChargesNights', { count: calculateNights() })}
                  </Typography>
                </Grid>
                <Grid sx={{ textAlign: 'right' }} size={4}>
                  <Typography variant="body2" sx={{ fontWeight: 600 }}>
                    {formatCurrency(charges.roomCharges)}
                  </Typography>
                </Grid>

                {/* Service Tax */}
                {isPositiveMoney(charges.serviceTax) && (
                  <>
                    <Grid size={8}>
                      <Typography variant="body2" sx={{
                        color: "text.secondary"
                      }}>
                        {t('checkout.serviceTaxPct', { rate: hotelSettings.service_tax_rate })}
                      </Typography>
                    </Grid>
                    <Grid sx={{ textAlign: 'right' }} size={4}>
                      <Typography variant="body2">
                        {formatCurrency(charges.serviceTax)}
                      </Typography>
                    </Grid>
                  </>
                )}

                {/* Tourism Tax — billed per night */}
                {isPositiveMoney(charges.tourismTax) && (() => {
                  const nights = calculateNights();
                  if (isHourlyBooking || nights <= 0) {
                    return (
                      <React.Fragment key="tt-single">
                        <Grid size={8}>
                          <Typography variant="body2" sx={{
                            color: "text.secondary"
                          }}>
                            {t('checkout.tourismTax')}
                          </Typography>
                        </Grid>
                        <Grid sx={{ textAlign: 'right' }} size={4}>
                          <Typography variant="body2">
                            {formatCurrency(charges.tourismTax)}
                          </Typography>
                        </Grid>
                      </React.Fragment>
                    );
                  }
                    const perNight = divideMoney(charges.tourismTax, nights);
                  const checkIn = parseLocalDate(booking.check_in_date);
                  return Array.from({ length: nights }, (_, i) => {
                    const date = formatLocalDate(addLocalDays(checkIn, i));
                    return (
                      <React.Fragment key={`tt-${i}`}>
                        <Grid size={8}>
                          <Typography variant="body2" sx={{
                            color: "text.secondary"
                          }}>
                            {t('checkout.tourismTaxDay', { date: formatHotelDate(date) })}
                          </Typography>
                        </Grid>
                        <Grid sx={{ textAlign: 'right' }} size={4}>
                          <Typography variant="body2">
                            {formatCurrency(perNight)}
                          </Typography>
                        </Grid>
                      </React.Fragment>
                    );
                  });
                })()}

                {/* Extra Bed */}
                {isPositiveMoney(charges.extraBedCharge) && (
                  <>
                    <Grid size={8}>
                      <Typography variant="body2" sx={{
                        color: "text.secondary"
                      }}>
                        {t('checkout.extraBedCharge')}
                      </Typography>
                    </Grid>
                    <Grid sx={{ textAlign: 'right' }} size={4}>
                      <Typography variant="body2">
                        {formatCurrency(charges.extraBedCharge)}
                      </Typography>
                    </Grid>
                    {isPositiveMoney(charges.extraBedServiceTax) && (
                      <>
                        <Grid size={8}>
                          <Typography
                            variant="body2"
                            sx={{
                              color: "text.secondary",
                              pl: 2
                            }}>
                            {t('checkout.serviceTaxPct', { rate: hotelSettings.service_tax_rate })}
                          </Typography>
                        </Grid>
                        <Grid sx={{ textAlign: 'right' }} size={4}>
                          <Typography variant="body2">
                            {formatCurrency(charges.extraBedServiceTax)}
                          </Typography>
                        </Grid>
                      </>
                    )}
                  </>
                )}



                <Grid size={12}>
                  <Divider sx={{ my: 1 }} />
                </Grid>

                {/* Subtotal */}
                <Grid size={8}>
                  <Typography variant="body2" sx={{ fontWeight: 600 }}>
                    {t('ledger.invoice.subtotal')}
                  </Typography>
                </Grid>
                <Grid sx={{ textAlign: 'right' }} size={4}>
                  <Typography variant="body2" sx={{ fontWeight: 600 }}>
                    {formatCurrency(charges.subtotal)}
                  </Typography>
                </Grid>

                {/* Deposit status — the same resolution wording the preview
                    step's readiness strip uses. */}
                {depositResolution.status !== 'none' && (
                  <>
                    <Grid size={8}>
                      <Typography variant="body2">
                        {t('deposit.securityDeposit')}
                      </Typography>
                      <Typography variant="caption" sx={{
                        color: "text.secondary"
                      }}>
                        {depositResolution.status === 'waived' && depositWaiveReason
                          ? depositWaiveReason
                          : t('deposit.summary', { status: depositResolutionWording })}
                      </Typography>
                    </Grid>
                    <Grid sx={{ textAlign: 'right' }} size={4}>
                      <StatusChip
                        status={depositResolution.status}
                        label={t(DEPOSIT_STATUS_CHIP[depositResolution.status].labelKey)}
                        tone={DEPOSIT_STATUS_CHIP[depositResolution.status].tone}
                        sx={{ height: 20, fontSize: '0.7rem' }}
                      />
                    </Grid>
                  </>
                )}

                <Grid size={12}>
                  <Divider sx={{ my: 1 }} />
                </Grid>

                {isPositiveMoney(charges.complimentaryDeduction) && (
                  <>
                    <Grid size={8}>
                      <Typography variant="body2" color="success.main">
                        {tOr('checkout.complimentaryDeduction', 'Complimentary Deduction')}
                      </Typography>
                    </Grid>
                    <Grid sx={{ textAlign: 'right' }} size={4}>
                      <Typography variant="body2" color="success.main" sx={{ fontWeight: 600 }}>
                        - {formatCurrency(charges.complimentaryDeduction)}
                      </Typography>
                    </Grid>
                  </>
                )}

                {isPositiveMoney(charges.discountAmount) && (
                  <>
                    <Grid size={8}>
                      <Typography variant="body2" color="success.main">
                        {tOr('checkout.discountDeduction', 'Discount')}
                      </Typography>
                    </Grid>
                    <Grid sx={{ textAlign: 'right' }} size={4}>
                      <Typography variant="body2" color="success.main" sx={{ fontWeight: 600 }}>
                        - {formatCurrency(charges.discountAmount)}
                      </Typography>
                    </Grid>
                  </>
                )}

                {/* Grand Total */}
                <Grid size={8}>
                  <Typography variant="h6" sx={{ fontWeight: 700 }}>
                    {charges.grandTotal >= 0 ? t('checkout.totalCollect') : t('checkout.totalRefund')}
                  </Typography>
                </Grid>
                <Grid sx={{ textAlign: 'right' }} size={4}>
                  <Typography
                    variant="h5"
                    color={charges.grandTotal >= 0 ? 'primary' : 'success'}
                    sx={{ fontWeight: 700 }}
                  >
                    {formatCurrency(Math.abs(charges.grandTotal))}
                  </Typography>
                </Grid>
              </Grid>
            </Paper>
            {/* Readiness — the same strip the preview step shows, in place
                of the old duplicate deposit wording. */}
            {readinessStrip}
          </Box>)
        )}
      </DialogContent>
      {/* Three actions render per step; ms labels run ~25% longer than en, so
          let the row wrap instead of overflowing a narrow viewport. */}
      <DialogActions sx={{ px: 3, py: 2, flexWrap: 'wrap', rowGap: 1 }}>
        {readOnly ? (
          <>
            <Button onClick={onClose}>{t('common:actions.close')}</Button>
            <Button
              variant="outlined"
              onClick={handleDownloadPdf}
              startIcon={<PictureAsPdfIcon />}
            >{t('common:actions.downloadPdf')}</Button>
            <Button
              variant="outlined"
              onClick={handlePrint}
              startIcon={<PrintIcon />}
            >{t('checkout.printInvoice')}</Button>
            <GroupReceiptButton bookingId={Number(booking.id)} hotelSettings={hotelSettings} />
          </>
        ) : checkoutStep === 'preview' ? (
          <>
            <Button onClick={onClose}>{t('common:actions.cancel')}</Button>
            <Button
              variant="outlined"
              onClick={handleDownloadPdf}
              startIcon={<PictureAsPdfIcon />}
              disabled={blockers.length > 0}
            >{t('common:actions.downloadPdf')}</Button>
            <Button
              variant="outlined"
              onClick={handlePrint}
              startIcon={<PrintIcon />}
              disabled={blockers.length > 0}
            >{t('checkout.printPreview')}</Button>
            <GroupReceiptButton bookingId={Number(booking.id)} hotelSettings={hotelSettings} />
            <Button
              variant="contained"
              onClick={handleProceedToConfirm}
              startIcon={<CheckIcon />}
              disabled={blockers.length > 0}
            >{t('checkout.proceedCheckout')}</Button>
          </>
        ) : (
          <>
            <Button onClick={handleBackToPreview}>{t('checkout.backToInvoice')}</Button>
            <Box sx={{ flex: 1 }} />
            <Button onClick={onClose} disabled={loading}>{t('common:actions.cancel')}</Button>
            <Button
              variant="contained"
              onClick={handleConfirmCheckout}
              disabled={loading}
              startIcon={loading ? <CircularProgress size={20} /> : <CheckIcon />}
            >
              {loading ? t('common:state.processing') : t('checkout.titleConfirm')}
            </Button>
          </>
        )}
      </DialogActions>
      <CheckoutInvoicePrintView
        booking={booking}
        hotelSettings={hotelSettings}
        guestCompanyName={guestCompanyName}
        guestAddress={guestAddress}
        guestPhone={guestPhone}
        guestIcNumber={guestIcNumber}
        payments={payments}
        charges={charges}
        editableDailyRates={editableDailyRates}
        depositRefunded={depositRefunded}
        depositWaived={depositWaived || depositResolution.status === 'waived'}
        depositWaiveReason={depositWaiveReason}
        depositForfeited={
          depositResolution.status === 'forfeited'
          || depositResolution.status === 'partially_forfeited'
        }
        balanceDue={balanceDue}
        isHourlyBooking={isHourlyBooking}
        calculateNights={calculateNights}
        getActualCheckoutDate={getActualCheckoutDate}
        isEarlyCheckout={isEarlyCheckout}
        isLateCheckout={isLateCheckout}
        formatBookingStatus={formatBookingStatus}
        formatCurrency={formatCurrency}
      />
      <ReasonDialog
        open={reasonPrompt !== null}
        title={reasonPrompt?.kind === 'void'
          ? t('checkout.confirm.voidPayment.title')
          : reasonPrompt?.kind === 'revertRefund'
            ? t('checkout.confirm.revertRefund.title')
            : t('checkout.confirm.restoreDeposit.title')}
        message={reasonPrompt?.kind === 'void'
          ? t('checkout.confirm.voidPayment.message', {
            amount: formatCurrency(toMoneyNumber(reasonPrompt.payment.total_amount)),
          })
          : reasonPrompt?.kind === 'revertRefund'
            ? t('checkout.confirm.revertRefund.message')
            : t('checkout.confirm.restoreDeposit.message')}
        notice={reasonPrompt?.kind === 'void'
          && voidPreview?.day_closed
          && voidPreview.reversal_date
          && voidPreview.payment_id === reasonPrompt.payment.id
          ? t('checkout.confirm.voidPayment.closedDayWarning', {
            originalDate: formatHotelDate(voidPreview.original_business_date),
            reversalDate: formatHotelDate(voidPreview.reversal_date),
            amount: formatCurrency(toMoneyNumber(reasonPrompt.payment.total_amount)),
          })
          : undefined}
        confirmText={reasonPrompt?.kind === 'void'
          ? t('checkout.confirm.voidPayment.confirmText')
          : reasonPrompt?.kind === 'revertRefund'
            ? t('checkout.confirm.revertRefund.confirmText')
            : t('checkout.confirm.restoreDeposit.confirmText')}
        severity={reasonPrompt?.kind === 'void' ? 'error' : 'warning'}
        onConfirm={handleReasonConfirm}
        onCancel={() => setReasonPrompt(null)}
      />
      <AdjustPaymentDateDialog
        open={dateAdjustPayment !== null}
        payment={dateAdjustPayment}
        onClose={() => setDateAdjustPayment(null)}
        onSuccess={async (updated) => {
          setPayments((prev) => prev.map((p) => (p.id === updated.id ? updated : p)));
          await reloadPayments();
          await Promise.all([
            invalidateInvoiceState(),
            queryClient.invalidateQueries({ queryKey: queryKeys.nightAudit.all }),
            queryClient.invalidateQueries({ queryKey: queryKeys.analytics.all }),
            queryClient.invalidateQueries({ queryKey: queryKeys.reports.all }),
            queryClient.invalidateQueries({ queryKey: queryKeys.audit.all }),
            queryClient.invalidateQueries({ queryKey: queryKeys.shifts.all }),
            queryClient.invalidateQueries({ queryKey: queryKeys.dashboard.all }),
          ]);
        }}
      />
    </Dialog>
  );
};

export default CheckoutInvoiceModal;
