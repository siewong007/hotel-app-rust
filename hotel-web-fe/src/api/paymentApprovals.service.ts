import { api } from './client';
import { withRetry } from '../utils/retry';
import type { PaymentActionResponse, PendingPaymentPage } from '../types';
import type { AuditLogEntry } from '../types/audit.types';
import { grpcEnabled } from './grpc/flags';
import * as grpcPayments from './grpc/payments';

export class PaymentApprovalsService {
  /**
   * Get a page of pending guest payment claims (bank-transfer or PayPal) for
   * the staff review queue.
   */
  static async listPending(params: {
    page?: number;
    perPage?: number;
  } = {}): Promise<PendingPaymentPage> {
    if (grpcEnabled('payments')) {
      return await grpcPayments.listPending(params);
    }
    const searchParams: Record<string, string> = {};
    if (params.page !== undefined) searchParams.page = String(params.page);
    if (params.perPage !== undefined) searchParams.per_page = String(params.perPage);

    return await withRetry(
      () => api.get('admin/payments/pending', { searchParams }).json<PendingPaymentPage>(),
      { maxAttempts: 3, initialDelay: 1000 }
    );
  }

  /**
   * Approve a pending payment claim. Completes the payment and confirms the
   * booking in one action.
   */
  static async approve(paymentId: number): Promise<PaymentActionResponse> {
    if (grpcEnabled('payments')) {
      return await grpcPayments.approve(paymentId);
    }
    return await api.put(`admin/payments/${paymentId}/approve`).json<PaymentActionResponse>();
  }

  /**
   * Every guest bank-transfer claim still awaiting a staff decision, oldest
   * first. Feeds reception's non-dismissable urgent alert; gated on
   * `payments:approve` server-side.
   */
  static async listUrgentClaims(): Promise<PendingPaymentPage> {
    if (grpcEnabled('payments')) {
      return await grpcPayments.listUrgentClaims();
    }
    return await api.get('admin/payments/urgent-claims').json<PendingPaymentPage>();
  }

  static async listHistory(params: { page?: number; perPage?: number } = {}): Promise<PendingPaymentPage> {
    if (grpcEnabled('payments')) {
      return await grpcPayments.listHistory(params);
    }
    const searchParams: Record<string, string> = {};
    if (params.page !== undefined) searchParams.page = String(params.page);
    if (params.perPage !== undefined) searchParams.per_page = String(params.perPage);
    return await withRetry(
      () => api.get('admin/payments/history', { searchParams }).json<PendingPaymentPage>(),
      { maxAttempts: 3, initialDelay: 1000 },
    );
  }

  static async downloadReceipt(paymentId: number): Promise<Blob> {
    return await api.get(`admin/payments/${paymentId}/receipt`).blob();
  }

  /**
   * Reject a pending payment claim. A booking awaiting confirmation returns to
   * `pending_payment` so the guest can pay again; the server refuses (409) when
   * staff already moved the booking on by hand (e.g. confirmed it).
   */
  static async reject(paymentId: number, reason: string): Promise<PaymentActionResponse> {
    if (grpcEnabled('payments')) {
      return await grpcPayments.reject(paymentId, reason);
    }
    return await api
      .put(`admin/payments/${paymentId}/reject`, { json: { reason } })
      .json<PaymentActionResponse>();
  }

  /**
   * Recent PayPal payment/webhook conflicts for the approvals banner. Narrow
   * `payments:read`-gated endpoint — approvers do not hold `audit:read`.
   */
  static async paypalConflicts(): Promise<{ events: AuditLogEntry[]; total: number }> {
    return await withRetry(
      () => api.get('admin/payments/paypal-conflicts').json<{ events: AuditLogEntry[]; total: number }>(),
      { maxAttempts: 3, initialDelay: 1000 }
    );
  }

  static async requestReceipt(paymentId: number, message?: string): Promise<void> {
    if (grpcEnabled('payments')) {
      return await grpcPayments.requestReceipt(paymentId, message);
    }
    await api.post(`admin/payments/${paymentId}/request-receipt`, {
      json: { message: message?.trim() || null },
    });
  }
}
