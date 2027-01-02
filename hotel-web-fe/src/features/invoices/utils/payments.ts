import { subtractMoney, sumMoney, toMoneyNumber } from '../../../utils/money';
import type { CheckoutPaymentRecord } from '../types';

// Deposit-type rows carry collected money but are not bill settlement:
// `deposit` is held collateral owed back to the guest, and `deposit_forfeited`
// is income kept by the hotel. The backend's total_paid excludes both
// (services/payments.rs: payment_type NOT IN ('refund','deposit','deposit_forfeited')),
// and the checkout modal must match that predicate exactly — counting a held
// deposit as a bill payment is what produced the false "Overpayment" incident.
const DEPOSIT_LIKE_TYPES = ['deposit', 'deposit_forfeited'];
const NON_BILL_SETTLEMENT_TYPES = ['refund', 'deposit', 'deposit_forfeited', 'service', 'damage'];

export const isDepositLikePayment = (payment: CheckoutPaymentRecord): boolean =>
  DEPOSIT_LIKE_TYPES.includes((payment.payment_type || '').toLowerCase());

const isBillSettlementType = (payment: CheckoutPaymentRecord): boolean =>
  !NON_BILL_SETTLEMENT_TYPES.includes((payment.payment_type || 'booking').toLowerCase());

// Net completed payments that settle the room/bill charge — mirrors the
// backend `RECOMPUTE_BOOKING_PAYMENT_STATUS_SQL` / `bookings/queries.rs`
// `net_paid` formula (excluding deposit, service, damage, and subtracting
// any unlinked room-charge refunds).
export const settledPaymentsTotal = (payments: CheckoutPaymentRecord[]): number => {
  const completedBill = sumMoney(
    payments
      .filter((p) => p.payment_status === 'completed' && isBillSettlementType(p))
      .map((p) => Math.max(0, subtractMoney(toMoneyNumber(p.total_amount), toMoneyNumber(p.refund_amount)))),
  );
  const roomChargeRefunds = sumMoney(
    payments
      .filter(
        (p) =>
          p.payment_status !== 'void'
          && (p.payment_type || '').toLowerCase() === 'refund'
          && (p.notes || '').startsWith('Room charge refunded'),
      )
      .map((p) => p.total_amount),
  );
  const refundedOriginals = sumMoney(
    payments
      .filter((p) => p.payment_status === 'refunded' && isBillSettlementType(p))
      .map((p) => Math.max(0, subtractMoney(toMoneyNumber(p.total_amount), toMoneyNumber(p.refund_amount)))),
  );
  const extraRefundDeduction = Math.max(0, subtractMoney(roomChargeRefunds, refundedOriginals));
  return Math.max(0, subtractMoney(completedBill, extraRefundDeduction));
};

/**
 * Shortest staff reason the backend accepts for a void, refund note,
 * refund revert or deposit restore (`required_staff_reason`, trimmed).
 */
export const MIN_STAFF_REASON_LENGTH = 3;

/** Whether a typed staff reason is long enough to submit. */
export const isValidStaffReason = (reason: string): boolean =>
  reason.trim().length >= MIN_STAFF_REASON_LENGTH;
