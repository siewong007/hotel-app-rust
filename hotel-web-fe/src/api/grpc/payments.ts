// gRPC implementations of staff Payment & PaymentApproval methods — same
// public signatures and REST-shaped return values as InvoicesService and
// PaymentApprovalsService.

import { paymentClient } from '../grpcClient';
import { t } from '../../i18n';
import { withRetry } from '../../utils/retry';
import {
  bookingName,
  gdateToString,
  majorToMoney,
  moneyToMajor,
  nameId,
  paymentName,
  toGrpcError,
  tsToIso,
} from './convert';
import type {
  PaymentActionResult as PbPaymentActionResult,
  PaymentEntry as PbPaymentEntry,
  PaymentVoidPreview as PbPaymentVoidPreview,
  PaymentWorkflowSummary as PbPaymentWorkflowSummary,
  PendingPaymentEntry as PbPendingPaymentEntry,
} from '../../gen/hotel/payments/v1/payment_pb';
import type { PaymentVoidPreview } from '../invoices.service';
import type {
  PaymentActionResponse,
  PaymentWorkflowSummary,
  PendingPaymentEntry,
  PendingPaymentPage,
} from '../../types';

// ---------------------------------------------------------------------------
// pb → REST shapes
// ---------------------------------------------------------------------------

export function paymentEntryFromPb(p: PbPaymentEntry): Record<string, unknown> {
  const major = moneyToMajor(p.totalAmount) ?? 0;
  return {
    id: nameId(p.name),
    booking_id: nameId(p.booking),
    total_amount: major.toFixed(2),
    payment_method: p.paymentMethod,
    payment_type: p.paymentType ?? null,
    payment_status: p.paymentStatus ?? null,
    transaction_reference: p.transactionReference ?? null,
    notes: p.notes ?? null,
    ...(p.paymentDate !== undefined ? { payment_date: p.paymentDate } : {}),
    created_at: tsToIso(p.createdAt) ?? '',
    void_reason: p.voidReason ?? null,
    voided_at: tsToIso(p.voidedAt) ?? null,
    voided_by_name: p.voidedByName ?? null,
    void_reversal_date: gdateToString(p.voidReversalDate) ?? null,
    approved_by_name: p.approvedByName ?? null,
    approved_at: tsToIso(p.approvedAt) ?? null,
  };
}

export function paymentWorkflowSummaryFromPb(
  s: PbPaymentWorkflowSummary,
): PaymentWorkflowSummary {
  return {
    booking_id: nameId(s.booking),
    booking_status: s.bookingStatus,
    payment_status: s.paymentStatus,
    total_amount: moneyToMajor(s.totalAmount) ?? 0,
    total_paid: moneyToMajor(s.totalPaid) ?? 0,
    total_refunded: moneyToMajor(s.totalRefunded) ?? 0,
    balance_due: moneyToMajor(s.balanceDue) ?? 0,
    deposit_collected: moneyToMajor(s.depositCollected) ?? 0,
    deposit_refunded: moneyToMajor(s.depositRefunded) ?? 0,
    deposit_forfeited: moneyToMajor(s.depositForfeited) ?? 0,
    has_failed_payment: s.hasFailedPayment,
    next_action: s.nextAction,
    warnings: [...s.warnings],
  };
}

export function paymentVoidPreviewFromPb(p: PbPaymentVoidPreview): PaymentVoidPreview {
  return {
    payment_id: nameId(p.payment),
    original_business_date: gdateToString(p.originalBusinessDate) ?? '',
    day_closed: p.dayClosed,
    last_closed_audit_date: gdateToString(p.lastClosedAuditDate) ?? null,
    reversal_date: gdateToString(p.reversalDate) ?? null,
  };
}

export function pendingPaymentEntryFromPb(e: PbPendingPaymentEntry): PendingPaymentEntry {
  const amount = moneyToMajor(e.amount) ?? 0;
  return {
    id: nameId(e.name),
    booking_id: nameId(e.booking),
    booking_number: e.bookingNumber ?? null,
    guest_id: e.guest !== undefined ? nameId(e.guest) : null,
    guest_name: e.guestName ?? null,
    amount: amount.toFixed(2),
    payment_method: e.paymentMethod,
    status: e.status,
    reference: e.reference ?? null,
    notes: e.notes ?? null,
    created_at: tsToIso(e.createdAt) ?? '',
    receipt_requested: e.receiptRequested,
    receipt_uploaded: e.receiptUploaded,
    receipt_file_available: e.receiptFileAvailable,
    processed_at: tsToIso(e.processedAt) ?? null,
    processed_by_name: e.processedByName ?? null,
    decision_reason: e.decisionReason ?? null,
    check_in_date: gdateToString(e.checkInDate) ?? '',
    check_out_date: gdateToString(e.checkOutDate) ?? '',
    room_number: e.roomNumber ?? null,
    booking_status: e.bookingStatus,
  };
}

function actionResponseFromPb(r: PbPaymentActionResult): PaymentActionResponse {
  return {
    payment_id: nameId(r.payment),
    status: r.status,
    booking_status: r.bookingStatus ?? null,
  };
}

// ---------------------------------------------------------------------------
// Staff payments RPCs (InvoicesService)
// ---------------------------------------------------------------------------

export async function recordPayment(data: {
  booking_id: number;
  amount: number;
  payment_method: string;
  payment_type?: string;
  transaction_reference?: string;
  notes?: string;
  payment_date?: string;
  idempotency_key: string;
}): Promise<Record<string, unknown>> {
  try {
    const res = await paymentClient().recordPayment({
      booking: bookingName(Number(data.booking_id)),
      amount: majorToMoney(data.amount),
      paymentMethod: data.payment_method,
      paymentType: data.payment_type,
      transactionReference: data.transaction_reference,
      notes: data.notes,
      paymentDate: data.payment_date,
      idempotencyKey: data.idempotency_key,
    });
    return paymentEntryFromPb(res.payment!);
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function getBookingPayments(
  bookingId: string | number,
): Promise<Record<string, unknown>[]> {
  try {
    const res = await paymentClient().listBookingPayments({
      booking: bookingName(bookingId),
    });
    return res.payments.map(paymentEntryFromPb);
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function getPaymentWorkflowSummary(
  bookingId: string | number,
): Promise<PaymentWorkflowSummary> {
  try {
    const res = await paymentClient().getPaymentWorkflowSummary({
      booking: bookingName(bookingId),
    });
    return paymentWorkflowSummaryFromPb(res.summary!);
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function refundDeposit(
  bookingId: string | number,
  paymentMethod: string,
  amount: number,
  extras: { transaction_reference?: string; note: string },
): Promise<Record<string, unknown>> {
  try {
    const transactionReference = extras.transaction_reference?.trim() || undefined;
    const res = await paymentClient().refundDeposit({
      booking: bookingName(bookingId),
      paymentMethod,
      amount: majorToMoney(amount),
      transactionReference,
      note: extras.note.trim(),
      requestId: '',
    });
    return paymentEntryFromPb(res.payment!);
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function forfeitDeposit(
  bookingId: string | number,
  amount: number,
  reason: string,
  notes?: string,
): Promise<Record<string, unknown>> {
  try {
    const trimmedNotes = notes?.trim() || undefined;
    const res = await paymentClient().forfeitDeposit({
      booking: bookingName(bookingId),
      amount: majorToMoney(amount),
      reason,
      notes: trimmedNotes,
      requestId: '',
    });
    return paymentEntryFromPb(res.payment!);
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function revertDepositRefund(
  bookingId: string | number,
  reason: string,
): Promise<Record<string, unknown>> {
  try {
    const res = await paymentClient().revertDepositRefund({
      booking: bookingName(bookingId),
      reason,
      requestId: '',
    });
    return {
      booking_id: nameId(res.booking),
      reverted_payment_id: nameId(res.revertedPayment),
      deposit_refunded: res.depositRefunded,
      void_reversal_date: gdateToString(res.voidReversalDate) ?? null,
    };
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function revertDepositVoid(
  bookingId: string | number,
  reason: string,
): Promise<Record<string, unknown>> {
  try {
    const res = await paymentClient().revertDepositVoid({
      booking: bookingName(bookingId),
      reason,
      requestId: '',
    });
    return {
      booking_id: nameId(res.booking),
      reverted_payment_id: nameId(res.revertedPayment),
      deposit_restored: res.depositRestored,
    };
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function updatePayment(
  paymentId: number,
  data: {
    amount?: number;
    payment_method?: string;
    transaction_reference?: string;
    notes?: string;
    payment_date?: string;
    amount_change_reason?: string;
  },
): Promise<Record<string, unknown>> {
  try {
    const trimmedReason = data.amount_change_reason?.trim() || undefined;
    const res = await paymentClient().updatePayment({
      name: paymentName(paymentId),
      amount: majorToMoney(data.amount),
      paymentMethod: data.payment_method,
      transactionReference: data.transaction_reference,
      notes: data.notes,
      paymentDate: data.payment_date,
      amountChangeReason: trimmedReason,
      requestId: '',
    });
    return paymentEntryFromPb(res.payment!);
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function getVoidPreview(paymentId: number): Promise<PaymentVoidPreview> {
  try {
    const res = await paymentClient().getPaymentVoidPreview({
      name: paymentName(paymentId),
    });
    return paymentVoidPreviewFromPb(res.preview!);
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function voidPayment(
  paymentId: number,
  reason: string,
): Promise<Record<string, unknown>> {
  try {
    const res = await paymentClient().voidPayment({
      name: paymentName(paymentId),
      reason,
      requestId: '',
    });
    const id = nameId(res.payment);
    return {
      success: res.success,
      message: res.message,
      deleted_id: id,
      voided_id: id,
      void_reversal_date: gdateToString(res.voidReversalDate) ?? null,
    };
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

// ---------------------------------------------------------------------------
// Payment approvals RPCs (PaymentApprovalsService)
// ---------------------------------------------------------------------------

export async function listPending(params: {
  page?: number;
  perPage?: number;
} = {}): Promise<PendingPaymentPage> {
  try {
    const res = await withRetry(
      () =>
        paymentClient().listPendingPayments({
          page: BigInt(params.page ?? 0),
          perPage: BigInt(params.perPage ?? 0),
        }),
      { maxAttempts: 3, initialDelay: 1000 },
    );
    return {
      items: res.items.map(pendingPaymentEntryFromPb),
      total: Number(res.total),
    };
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function listUrgentClaims(): Promise<PendingPaymentPage> {
  try {
    const res = await paymentClient().listUrgentBankTransferClaims({});
    return {
      items: res.items.map(pendingPaymentEntryFromPb),
      total: Number(res.total),
    };
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function listHistory(params: {
  page?: number;
  perPage?: number;
} = {}): Promise<PendingPaymentPage> {
  try {
    const res = await withRetry(
      () =>
        paymentClient().listPaymentApprovalHistory({
          page: BigInt(params.page ?? 0),
          perPage: BigInt(params.perPage ?? 0),
        }),
      { maxAttempts: 3, initialDelay: 1000 },
    );
    return {
      items: res.items.map(pendingPaymentEntryFromPb),
      total: Number(res.total),
    };
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function approve(paymentId: number): Promise<PaymentActionResponse> {
  try {
    const res = await paymentClient().approvePayment({
      name: paymentName(paymentId),
      requestId: '',
    });
    return actionResponseFromPb(res.result!);
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function reject(paymentId: number, reason: string): Promise<PaymentActionResponse> {
  try {
    const res = await paymentClient().rejectPayment({
      name: paymentName(paymentId),
      reason,
      requestId: '',
    });
    return actionResponseFromPb(res.result!);
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function requestReceipt(paymentId: number, message?: string): Promise<void> {
  try {
    await paymentClient().requestPaymentReceipt({
      name: paymentName(paymentId),
      message: message?.trim() || undefined,
      requestId: '',
    });
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}
