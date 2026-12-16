import { useState, useEffect, useCallback, useRef } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import { BookingWithDetails, CustomerLedger, CustomerLedgerPayment } from '../../../types';
import { GuestsService, RoomsService } from '../../../api';
import { InvoicesService } from '../../../api/invoices.service';
import { LedgerService } from '../../../api/ledger.service';
import { queryStaleTime } from '../../../api/queryConfig';
import { queryKeys } from '../../../api/queryKeys';
import { getHotelSettings, HotelSettings } from '../../../utils/hotelSettings';
import type { CheckoutPaymentRecord } from '../types';
import { formatLocalDate, parseLocalDate, addLocalDays } from '../../../utils/date';
import { toMoneyNumber } from '../../../utils/money';

// Map a company city-ledger payment onto the shared payment-row shape so the
// invoice modal can render ledger payments the same way it renders booking
// payments. Company-billed bookings record their payments against the customer
// ledger (`customer_ledger_payments`), not the booking `payments` table.
function ledgerPaymentToRecord(payment: CustomerLedgerPayment): CheckoutPaymentRecord {
  return {
    id: payment.id,
    payment_status: 'completed',
    total_amount: payment.payment_amount,
    payment_method: payment.payment_method,
    payment_type: 'payment',
    transaction_reference: payment.payment_reference || payment.receipt_number || null,
    notes: payment.notes || null,
    payment_date: payment.payment_date,
    created_at: payment.created_at,
  };
}

export function useCheckoutInvoiceData(
  booking: BookingWithDetails | null,
  open: boolean,
  ledger?: CustomerLedger | null,
) {
  const queryClient = useQueryClient();
  const [hotelSettings, setHotelSettings] = useState<HotelSettings>(getHotelSettings());
  const [roomPrice, setRoomPrice] = useState(0);
  const [guestCompanyName, setGuestCompanyName] = useState('');
  const [guestAddress, setGuestAddress] = useState('');
  const [guestPhone, setGuestPhone] = useState('');
  const [guestIcNumber, setGuestIcNumber] = useState('');
  const [payments, setPayments] = useState<CheckoutPaymentRecord[]>([]);
  const [paymentsLoaded, setPaymentsLoaded] = useState(false);
  const [paymentsLoadError, setPaymentsLoadError] = useState(false);
  const [depositRefunded, setDepositRefunded] = useState(false);
  const [editableDailyRates, setEditableDailyRates] = useState<Record<string, number>>({});
  const requestSeqRef = useRef(0);
  const activeScopeRef = useRef<string | null>(null);
  const lastScopeRef = useRef<string | null>(null);

  const ledgerId = ledger?.id;
  const bookingId = booking?.id ?? null;
  const currentScopeKey = open && bookingId != null ? `${bookingId}:${ledgerId ?? 'booking'}` : null;

  const reloadPayments = useCallback(async () => {
    if (bookingId == null) return;
    const scopeKey = `${bookingId}:${ledgerId ?? 'booking'}`;
    if (activeScopeRef.current !== scopeKey) return;
    const reqId = ++requestSeqRef.current;
    const isCurrent = () => requestSeqRef.current === reqId && activeScopeRef.current === scopeKey;
    setPaymentsLoadError(false);

    // City-ledger receipts: payments live on the customer ledger, not the
    // booking. Source them from there so the modal reflects what was actually
    // collected (and the resulting balance due) for company-billed stays.
    if (ledgerId) {
      const queryKey = queryKeys.ledgers.payments(ledgerId);
      try {
        await queryClient.cancelQueries({ queryKey });
        if (!isCurrent()) return;
        const ledgerPayments = await queryClient.fetchQuery({
          queryKey,
          queryFn: () => LedgerService.getLedgerPayments(ledgerId),
          staleTime: 0,
        });
        if (!isCurrent()) return;
        setPayments((ledgerPayments || []).map(ledgerPaymentToRecord));
        setDepositRefunded(false);
        setPaymentsLoadError(false);
        setPaymentsLoaded(true);
      } catch {
        if (!isCurrent()) return;
        setPayments([]);
        setDepositRefunded(false);
        setPaymentsLoaded(false);
        setPaymentsLoadError(true);
      }
      return;
    }

    const queryKey = queryKeys.invoices.payments(bookingId);
    try {
      await queryClient.cancelQueries({ queryKey });
      if (!isCurrent()) return;
      const existing = await queryClient.fetchQuery({
        queryKey,
        queryFn: () => InvoicesService.getBookingPayments(bookingId),
        staleTime: 0,
      });
      if (!isCurrent()) return;
      // Keep every row — voided payments included. The folio groups already
      // filter by status at render time (completedPayments/refundedPayments
      // in the modal), and voided deposit rows are what deposit resolution
      // counts for the cancelled/restorable state. Dropping them here made
      // voided-deposit detection dead code in production.
      const normalizedPayments = (existing || []) as CheckoutPaymentRecord[];
      setPayments(normalizedPayments);
      // Detect a refunded keycard deposit structurally: refund_deposit writes
      // payment_type='refund' / status='refunded', and revert_deposit_refund
      // flips that row to 'void' — so status='refunded' alone is the test.
      // Matching on payment_type/notes too would leave a voided refund still
      // reading "refunded" after the revert.
      const hasRefund = normalizedPayments.some(
        (p) => p.payment_status === 'refunded'
      );
      setDepositRefunded(hasRefund);
      setPaymentsLoadError(false);
      setPaymentsLoaded(true);
    } catch {
      if (!isCurrent()) return;
      setPayments([]);
      setDepositRefunded(false);
      setPaymentsLoaded(false);
      setPaymentsLoadError(true);
    }
  }, [bookingId, queryClient, ledgerId]);

  useEffect(() => {
    if (!open || !booking || !currentScopeKey) {
      lastScopeRef.current = null;
      activeScopeRef.current = null;
      requestSeqRef.current += 1;
      setPayments([]);
      setDepositRefunded(false);
      setPaymentsLoaded(false);
      setPaymentsLoadError(false);
      return;
    }

    let cancelled = false;
    activeScopeRef.current = currentScopeKey;
    if (lastScopeRef.current !== currentScopeKey) {
      lastScopeRef.current = currentScopeKey;
      setPayments([]);
      setDepositRefunded(false);
      setPaymentsLoaded(false);
      setPaymentsLoadError(false);
    }

    const settings = getHotelSettings();
    setHotelSettings(settings);

    // Room price. Still the whole room list: there is no GET /rooms/{id}, and
    // rooms is a small, stable reference table (313 rows / ~227 kB) that every
    // operational screen already holds under this same key, so this is a cache
    // hit in practice. The guest list below was the one worth fixing.
    queryClient.ensureQueryData({
      queryKey: queryKeys.rooms.all,
      queryFn: () => RoomsService.getAllRooms(),
      staleTime: queryStaleTime.standard,
    }).then(rooms => {
      if (cancelled) return;
      const room = rooms.find(r => r.id.toString() === booking.room_id.toString());
      setRoomPrice(room ? toMoneyNumber(room.price_per_night) : 0);
    }).catch(() => {
      if (!cancelled) setRoomPrice(0);
    });

    // Guest contact block for the invoice header -- one guest, by id. This used
    // to download the entire guest table (1,731 rows / ~1,093 kB measured) to
    // read one phone number, IC and address.
    queryClient.ensureQueryData({
      queryKey: queryKeys.guests.detail(booking.guest_id),
      queryFn: () => GuestsService.getGuest(booking.guest_id),
      staleTime: queryStaleTime.standard,
    }).then(guest => {
      if (cancelled) return;
      if (guest) {
        setGuestCompanyName(guest.company_name || '');
        setGuestPhone(guest.phone || '');
        setGuestIcNumber(guest.ic_number || '');
        const parts = [
          guest.address_line1,
          guest.city,
          guest.state_province,
          guest.postal_code,
          guest.country,
        ].filter(Boolean);
        setGuestAddress(parts.join(', '));
      } else {
        setGuestCompanyName('');
        setGuestAddress('');
        setGuestPhone('');
        setGuestIcNumber('');
      }
    }).catch(() => {
      if (cancelled) return;
      setGuestCompanyName('');
      setGuestAddress('');
      setGuestPhone('');
      setGuestIcNumber('');
    });

    // Initialize editable daily rates
    const checkIn = parseLocalDate(booking.check_in_date);
    const checkOut = parseLocalDate(booking.check_out_date);
    const rawNights = Math.ceil((checkOut.getTime() - checkIn.getTime()) / (1000 * 60 * 60 * 24));
    const isHourly = booking.post_type === 'hourly' || rawNights === 0;
    if (!isHourly) {
      const pricePerNight = toMoneyNumber(booking.price_per_night);
      const rates: Record<string, number> = {};
      for (let i = 0; i < rawNights; i++) {
        const key = formatLocalDate(addLocalDays(checkIn, i));
        if (booking.daily_rates && typeof booking.daily_rates === 'object' && booking.daily_rates[key] !== undefined) {
          rates[key] = toMoneyNumber(booking.daily_rates[key]);
        } else {
          rates[key] = pricePerNight;
        }
      }
      setEditableDailyRates(rates);
    } else {
      setEditableDailyRates({});
    }

    // Load payments
    void reloadPayments();

    return () => {
      cancelled = true;
      activeScopeRef.current = null;
      requestSeqRef.current += 1;
    };
  }, [open, booking, currentScopeKey, queryClient, reloadPayments]);

  // Listen for hotel settings changes
  useEffect(() => {
    const handleSettingsChange = (event: CustomEvent) => {
      setHotelSettings(event.detail);
    };
    window.addEventListener('hotelSettingsChange', handleSettingsChange as EventListener);
    return () => window.removeEventListener('hotelSettingsChange', handleSettingsChange as EventListener);
  }, []);

  return {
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
  };
}
