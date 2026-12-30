import { api, toApiError } from './client';
import { t } from '../i18n';
import type { PaymentWorkflowSummary } from '../types';
import type { CheckoutPaymentRecord } from '../features/invoices/types';
import { grpcEnabled } from './grpc/flags';
import * as grpcPayments from './grpc/payments';

export class InvoicesService {
  static async getInvoicePreview(bookingId: string): Promise<any> {
    try {
      return await api.get(`invoices/preview/${bookingId}`).json<any>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async generateInvoice(bookingId: string): Promise<any> {
    try {
      return await api.post(`invoices/generate/${bookingId}`).json<any>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async recordPayment(data: {
    booking_id: number;
    amount: number;
    payment_method: string;
    payment_type?: string;
    transaction_reference?: string;
    notes?: string;
    payment_date?: string;
    idempotency_key: string;
  }): Promise<any> {
    try {
      // Ensure amount is a valid number
      const payload = {
        ...data,
        booking_id: Number(data.booking_id),
        amount: typeof data.amount === 'string' ? parseFloat(data.amount) : data.amount
      };
      if (grpcEnabled('payments')) {
        return await grpcPayments.recordPayment(payload);
      }
      return await api.post('payments/record-payment', { json: payload }).json<any>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async getBookingPayments(bookingId: string | number): Promise<any[]> {
    try {
      if (grpcEnabled('payments')) {
        return await grpcPayments.getBookingPayments(bookingId);
      }
      return await api.get(`payments/all-payments/${bookingId}`).json<any[]>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async getPaymentWorkflowSummary(bookingId: string | number): Promise<PaymentWorkflowSummary> {
    try {
      if (grpcEnabled('payments')) {
        return await grpcPayments.getPaymentWorkflowSummary(bookingId);
      }
      return await api.get(`payments/workflow-summary/${bookingId}`).json<PaymentWorkflowSummary>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async refundDeposit(
    bookingId: string | number,
    paymentMethod: string,
    amount: number,
    extras: { transaction_reference?: string; note: string },
  ): Promise<any> {
    try {
      // Ensure amount is a valid number
      const numericAmount = typeof amount === 'string' ? parseFloat(amount) : (amount || 0);
      if (grpcEnabled('payments')) {
        return await grpcPayments.refundDeposit(bookingId, paymentMethod, numericAmount, extras);
      }
      const json: Record<string, unknown> = { payment_method: paymentMethod, amount: numericAmount };
      // The reference is optional (stored on the refund row's
      // transaction_id); the note is mandatory — the backend rejects a
      // refund without one and appends it to the refund row notes.
      const transactionReference = extras.transaction_reference?.trim();
      if (transactionReference) json.transaction_reference = transactionReference;
      json.note = extras.note.trim();
      return await api.post(`payments/refund-deposit/${bookingId}`, { json }).json<any>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async forfeitDeposit(bookingId: string | number, amount: number, reason: string, notes?: string): Promise<any> {
    try {
      // Ensure amount is a valid number
      const numericAmount = typeof amount === 'string' ? parseFloat(amount) : (amount || 0);
      if (grpcEnabled('payments')) {
        return await grpcPayments.forfeitDeposit(bookingId, numericAmount, reason, notes);
      }
      const json: Record<string, unknown> = { amount: numericAmount, reason };
      // Optional staff notes — appended to the forfeit row's
      // 'Deposit forfeited: {reason}' text. Only sent when non-empty.
      const trimmedNotes = notes?.trim();
      if (trimmedNotes) json.notes = trimmedNotes;
      return await api.post(`payments/forfeit-deposit/${bookingId}`, { json }).json<any>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async revertDepositRefund(bookingId: string | number, reason: string): Promise<any> {
    try {
      if (grpcEnabled('payments')) {
        return await grpcPayments.revertDepositRefund(bookingId, reason);
      }
      return await api.post(`payments/revert-deposit-refund/${bookingId}`, { json: { reason } }).json<any>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async revertDepositVoid(bookingId: string | number, reason: string): Promise<any> {
    try {
      if (grpcEnabled('payments')) {
        return await grpcPayments.revertDepositVoid(bookingId, reason);
      }
      return await api.post(`payments/revert-deposit-void/${bookingId}`, { json: { reason } }).json<any>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async getUserInvoices(): Promise<any[]> {
    try {
      return await api.get('invoices').json<any[]>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  static async updatePayment(paymentId: number, data: {
    amount?: number;
    payment_method?: string;
    transaction_reference?: string;
    notes?: string;
    payment_date?: string;
    /** Required by the API when a posted bill payment's amount changes. */
    amount_change_reason?: string;
    /** Required by the API when a posted bill payment's method changes. */
    method_change_reason?: string;
  }): Promise<any> {
    try {
      const payload: Record<string, any> = {};
      if (data.amount !== undefined) {
        payload.amount = typeof data.amount === 'string' ? parseFloat(data.amount) : data.amount;
      }
      if (data.payment_method !== undefined) payload.payment_method = data.payment_method;
      if (data.transaction_reference !== undefined) payload.transaction_reference = data.transaction_reference;
      if (data.notes !== undefined) payload.notes = data.notes;
      if (data.payment_date !== undefined) payload.payment_date = data.payment_date;
      if (data.amount_change_reason !== undefined) {
        const trimmed = data.amount_change_reason.trim();
        if (trimmed) payload.amount_change_reason = trimmed;
      }
      if (data.method_change_reason !== undefined) {
        const trimmed = data.method_change_reason.trim();
        if (trimmed) payload.method_change_reason = trimmed;
      }

      if (grpcEnabled('payments')) {
        const grpcPayload = { ...payload };
        if (grpcPayload.method_change_reason && !grpcPayload.amount_change_reason) {
          grpcPayload.amount_change_reason = grpcPayload.method_change_reason;
        }
        return await grpcPayments.updatePayment(paymentId, grpcPayload);
      }
      return await api.patch(`payments/${paymentId}`, { json: payload }).json<any>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  /**
   * Read-only preview of how voiding this payment would post: whether its
   * business day is already closed by the night audit and, if so, the date
   * the automatic reversal would post on. Nothing is changed.
   */
  static async getVoidPreview(paymentId: number): Promise<PaymentVoidPreview> {
    try {
      if (grpcEnabled('payments')) {
        return await grpcPayments.getVoidPreview(paymentId);
      }
      return await api.get(`payments/${paymentId}/void-preview`).json<PaymentVoidPreview>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  /**
   * Void a payment. The row is kept with status 'void' (never deleted) and
   * the backend requires a staff reason; it records who voided it and when.
   */
  static async voidPayment(paymentId: number, reason: string): Promise<any> {
    try {
      if (grpcEnabled('payments')) {
        return await grpcPayments.voidPayment(paymentId, reason);
      }
      return await api.post(`payments/${paymentId}/void`, { json: { reason } }).json<any>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }

  /**
   * Adjust the business date of a completed bill payment (Manager/Admin).
   * Requires `payments:manage`, credential re-verification, and mandatory notes.
   */
  static async adjustPaymentDate(
    paymentId: number,
    data: AdjustPaymentDateInput,
  ): Promise<CheckoutPaymentRecord> {
    try {
      const payload: Record<string, string> = {
        payment_date: data.payment_date,
        notes: data.notes.trim(),
        password: data.password,
      };
      const trimmedTotp = data.totp_code?.trim();
      if (trimmedTotp) {
        payload.totp_code = trimmedTotp;
      }
      return await api
        .post(`payments/${paymentId}/adjust-date`, { json: payload })
        .json<CheckoutPaymentRecord>();
    } catch (error) {
      throw toApiError(error, t('generic', undefined, 'errors'));
    }
  }
}

export interface AdjustPaymentDateInput {
  payment_date: string;
  notes: string;
  password: string;
  totp_code?: string;
}

export interface PaymentVoidPreview {
  payment_id: number;
  /** Payment's business date (hotel timezone), YYYY-MM-DD. */
  original_business_date: string;
  /** True when the night audit has already closed that date. */
  day_closed: boolean;
  last_closed_audit_date: string | null;
  /** Where the automatic reversal would post; null while the day is open. */
  reversal_date: string | null;
}
