// gRPC implementations of LedgerService methods — same public signatures and
// REST-shaped return values as LedgerService in ../ledger.service.ts.

import { APIError } from '../client';
import { ledgerClient } from '../grpcClient';
import { t } from '../../i18n';
import { batchWithRetry, withRetry } from '../../utils/retry';
import { getPaginationState, toPaginationSearchParams } from '../../utils/pagination';
import {
  enumToRest,
  gdateToString,
  ledgerName,
  majorToMoney,
  moneyToMajor,
  nameId,
  restToEnum,
  stringToGdate,
  toGrpcError,
  tsToIso,
  bookingName,
  guestName,
} from './convert';
import {
  FolioType as PbFolioType,
  LedgerStatus as PbLedgerStatus,
  TransactionType as PbTransactionType,
} from '../../gen/hotel/ledgers/v1/ledger_pb';
import type {
  CustomerLedger as PbCustomerLedger,
  CustomerLedgerPayment as PbCustomerLedgerPayment,
  CustomerLedgerSummary as PbCustomerLedgerSummary,
} from '../../gen/hotel/ledgers/v1/ledger_pb';
import type {
  CompanyLedgerPaymentRequest,
  CompanyLedgerPaymentResponse,
  CustomerLedger,
  CustomerLedgerCreateRequest,
  CustomerLedgerPayment,
  CustomerLedgerPaymentRequest,
  CustomerLedgerSummary,
  CustomerLedgerUpdateRequest,
  CustomerLedgerWithPayments,
  FolioType,
  LedgerReversalRequest,
  LedgerVoidRequest,
  PostType,
  TransactionType,
} from '../../types';

// ---------------------------------------------------------------------------
// pb → REST shapes
// ---------------------------------------------------------------------------

export function ledgerFromPb(l: PbCustomerLedger): CustomerLedger {
  const status = (enumToRest(PbLedgerStatus, l.status) ?? 'pending') as CustomerLedger['status'];
  const folioType = enumToRest(PbFolioType, l.folioType) as FolioType | undefined;
  const txType = enumToRest(PbTransactionType, l.transactionType) as TransactionType | undefined;

  return {
    id: nameId(l.name),
    company_name: l.companyName,
    ...(l.companyRegistrationNumber !== undefined
      ? { company_registration_number: l.companyRegistrationNumber }
      : {}),
    ...(l.contactPerson !== undefined ? { contact_person: l.contactPerson } : {}),
    ...(l.contactEmail !== undefined ? { contact_email: l.contactEmail } : {}),
    ...(l.contactPhone !== undefined ? { contact_phone: l.contactPhone } : {}),
    ...(l.billingAddressLine1 !== undefined
      ? { billing_address_line1: l.billingAddressLine1 }
      : {}),
    ...(l.billingCity !== undefined ? { billing_city: l.billingCity } : {}),
    ...(l.billingState !== undefined ? { billing_state: l.billingState } : {}),
    ...(l.billingPostalCode !== undefined
      ? { billing_postal_code: l.billingPostalCode }
      : {}),
    ...(l.billingCountry !== undefined ? { billing_country: l.billingCountry } : {}),
    description: l.description,
    expense_type: l.expenseType,
    amount: moneyToMajor(l.amount) ?? 0,
    ...(l.currency !== undefined ? { currency: l.currency } : {}),
    status,
    paid_amount: moneyToMajor(l.paidAmount) ?? 0,
    balance_due: moneyToMajor(l.balanceDue) ?? 0,
    ...(l.paymentMethod !== undefined ? { payment_method: l.paymentMethod } : {}),
    ...(l.paymentReference !== undefined ? { payment_reference: l.paymentReference } : {}),
    ...(tsToIso(l.paymentDate) !== undefined ? { payment_date: tsToIso(l.paymentDate) } : {}),
    ...(l.booking !== undefined ? { booking_id: nameId(l.booking) } : {}),
    ...(gdateToString(l.checkInDate) !== undefined
      ? { check_in_date: gdateToString(l.checkInDate) }
      : {}),
    ...(gdateToString(l.checkOutDate) !== undefined
      ? { check_out_date: gdateToString(l.checkOutDate) }
      : {}),
    ...(l.guest !== undefined ? { guest_id: nameId(l.guest) } : {}),
    ...(l.invoiceNumber !== undefined ? { invoice_number: l.invoiceNumber } : {}),
    ...(gdateToString(l.invoiceDate) !== undefined
      ? { invoice_date: gdateToString(l.invoiceDate) }
      : {}),
    ...(gdateToString(l.dueDate) !== undefined ? { due_date: gdateToString(l.dueDate) } : {}),
    ...(l.notes !== undefined ? { notes: l.notes } : {}),
    ...(l.internalNotes !== undefined ? { internal_notes: l.internalNotes } : {}),
    ...(l.createdBy !== undefined ? { created_by: nameId(l.createdBy) } : {}),
    ...(l.updatedBy !== undefined ? { updated_by: nameId(l.updatedBy) } : {}),
    created_at: tsToIso(l.createdAt) ?? '',
    updated_at: tsToIso(l.updatedAt) ?? '',
    ...(l.folioNumber !== undefined ? { folio_number: l.folioNumber } : {}),
    ...(folioType !== undefined ? { folio_type: folioType } : {}),
    ...(txType !== undefined ? { transaction_type: txType } : {}),
    ...(l.postType !== undefined ? { post_type: l.postType as PostType } : {}),
    ...(l.departmentCode !== undefined ? { department_code: l.departmentCode } : {}),
    ...(l.transactionCode !== undefined ? { transaction_code: l.transactionCode } : {}),
    ...(l.roomNumber !== undefined ? { room_number: l.roomNumber } : {}),
    ...(gdateToString(l.postingDate) !== undefined
      ? { posting_date: gdateToString(l.postingDate) }
      : {}),
    ...(gdateToString(l.transactionDate) !== undefined
      ? { transaction_date: gdateToString(l.transactionDate) }
      : {}),
    ...(l.referenceNumber !== undefined ? { reference_number: l.referenceNumber } : {}),
    ...(l.cashier !== undefined ? { cashier_id: nameId(l.cashier) } : {}),
    ...(l.isReversal !== undefined ? { is_reversal: l.isReversal } : {}),
    ...(l.originalTransaction !== undefined
      ? { original_transaction_id: nameId(l.originalTransaction) }
      : {}),
    ...(l.reversalReason !== undefined ? { reversal_reason: l.reversalReason } : {}),
    ...(l.taxAmount ? { tax_amount: moneyToMajor(l.taxAmount) ?? 0 } : {}),
    ...(l.serviceCharge ? { service_charge: moneyToMajor(l.serviceCharge) ?? 0 } : {}),
    ...(l.netAmount ? { net_amount: moneyToMajor(l.netAmount) ?? 0 } : {}),
    ...(l.isPosted !== undefined ? { is_posted: l.isPosted } : {}),
    ...(tsToIso(l.postedAt) !== undefined ? { posted_at: tsToIso(l.postedAt) } : {}),
    ...(tsToIso(l.voidAt) !== undefined ? { void_at: tsToIso(l.voidAt) } : {}),
    ...(l.voidBy !== undefined ? { void_by: nameId(l.voidBy) } : {}),
    ...(l.voidReason !== undefined ? { void_reason: l.voidReason } : {}),
  };
}

export function ledgerPaymentFromPb(p: PbCustomerLedgerPayment): CustomerLedgerPayment {
  return {
    id: nameId(p.name),
    ledger_id: nameId(p.ledger),
    payment_amount: moneyToMajor(p.paymentAmount) ?? 0,
    payment_method: p.paymentMethod,
    ...(p.paymentReference !== undefined ? { payment_reference: p.paymentReference } : {}),
    payment_date: tsToIso(p.paymentDate) ?? '',
    ...(p.receiptNumber !== undefined ? { receipt_number: p.receiptNumber } : {}),
    ...(p.receiptFileUrl !== undefined ? { receipt_file_url: p.receiptFileUrl } : {}),
    ...(p.notes !== undefined ? { notes: p.notes } : {}),
    ...(p.processedBy !== undefined ? { processed_by: nameId(p.processedBy) } : {}),
    created_at: tsToIso(p.createdAt) ?? '',
  };
}

export function ledgerSummaryFromPb(s: PbCustomerLedgerSummary): CustomerLedgerSummary {
  return {
    total_entries: Number(s.totalEntries),
    total_amount: moneyToMajor(s.totalAmount) ?? 0,
    total_paid: moneyToMajor(s.totalPaid) ?? 0,
    total_outstanding: moneyToMajor(s.totalOutstanding) ?? 0,
    pending_count: Number(s.pendingCount),
    partial_count: Number(s.partialCount),
    overdue_count: Number(s.overdueCount),
  };
}

const LEDGER_UPDATE_FIELDS = new Set([
  'company_name',
  'company_registration_number',
  'contact_person',
  'contact_email',
  'contact_phone',
  'billing_address_line1',
  'billing_city',
  'billing_state',
  'billing_postal_code',
  'billing_country',
  'description',
  'expense_type',
  'amount',
  'currency',
  'status',
  'invoice_date',
  'due_date',
  'notes',
  'internal_notes',
  'post_type',
  'department_code',
  'transaction_code',
  'room_number',
  'reference_number',
  'tax_amount',
  'service_charge',
]);

// ---------------------------------------------------------------------------
// RPCs
// ---------------------------------------------------------------------------

export async function getLedgersPage(params: {
  page?: number;
  page_size?: number;
  limit?: number;
  offset?: number;
  search?: string;
  status?: string;
  company_name?: string;
  expense_type?: string;
  folio_type?: string;
  post_type?: string;
  department_code?: string;
  room_number?: string;
  invoice_state?: string;
  balance_state?: string;
  ui_status?: string;
  sort_by?: string;
  sort_order?: string;
} = {}): Promise<{ data: CustomerLedger[]; total: number; page: number; page_size: number }> {
  try {
    const pageParams = toPaginationSearchParams({
      page: params.page,
      pageSize: params.page_size,
    });
    const res = await withRetry(
      () =>
        ledgerClient().listLedgers({
          page: BigInt(pageParams.page),
          pageSize: BigInt(pageParams.page_size),
          limit: params.limit,
          offset: params.offset,
          search: params.search,
          status: restToEnum(PbLedgerStatus, params.status),
          companyName: params.company_name,
          expenseType: params.expense_type,
          folioType: restToEnum(PbFolioType, params.folio_type),
          postType: params.post_type,
          departmentCode: params.department_code,
          roomNumber: params.room_number,
          invoiceState: params.invoice_state,
          balanceState: params.balance_state,
          uiStatus: params.ui_status,
          sortBy: params.sort_by,
          sortOrder: params.sort_order,
        }),
      { maxAttempts: 3, initialDelay: 1000 },
    );
    return {
      data: res.ledgers.map(ledgerFromPb),
      total: Number(res.total),
      page: Number(res.page),
      page_size: Number(res.pageSize),
    };
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function getCustomerLedgers(params?: {
  status?: string;
  company_name?: string;
  expense_type?: string;
  folio_type?: string;
  post_type?: string;
  department_code?: string;
  room_number?: string;
}): Promise<CustomerLedger[]> {
  const pageSize = 500;
  const firstPage = await getLedgersPage({ ...params, page: 1, page_size: pageSize });
  const total = firstPage.total || firstPage.data.length;
  if (total <= pageSize) return firstPage.data;

  const totalPages = getPaginationState({ page: 1, pageSize, totalItems: total }).totalPages;
  const remainingPages = await batchWithRetry(
    Array.from({ length: totalPages - 1 }, (_, i) => () =>
      getLedgersPage({ ...params, page: i + 2, page_size: pageSize }),
    ),
    { maxAttempts: 3, initialDelay: 1000, concurrency: 2 },
  );

  return remainingPages.reduce((acc, res) => acc.concat(res.data), firstPage.data);
}

export async function getCustomerLedger(ledgerId: number): Promise<CustomerLedger> {
  try {
    const res = await ledgerClient().getLedger({ name: ledgerName(ledgerId) });
    return ledgerFromPb(res.ledger!);
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function getCustomerLedgerWithPayments(
  ledgerId: number,
): Promise<CustomerLedgerWithPayments> {
  try {
    const res = await ledgerClient().getLedgerWithPayments({ name: ledgerName(ledgerId) });
    return {
      ledger: ledgerFromPb(res.ledger!),
      payments: res.payments.map(ledgerPaymentFromPb),
    };
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function createCustomerLedger(
  data: CustomerLedgerCreateRequest,
): Promise<CustomerLedger> {
  try {
    const res = await ledgerClient().createLedger({
      ledger: {
        $typeName: 'hotel.ledgers.v1.CustomerLedger',
        name: '',
        companyName: data.company_name,
        companyRegistrationNumber: data.company_registration_number,
        contactPerson: data.contact_person,
        contactEmail: data.contact_email,
        contactPhone: data.contact_phone,
        billingAddressLine1: data.billing_address_line1,
        billingCity: data.billing_city,
        billingState: data.billing_state,
        billingPostalCode: data.billing_postal_code,
        billingCountry: data.billing_country,
        description: data.description,
        expenseType: data.expense_type,
        amount: majorToMoney(data.amount),
        currency: data.currency,
        status: PbLedgerStatus.UNSPECIFIED,
        booking: data.booking_id !== undefined ? bookingName(data.booking_id) : undefined,
        guest: data.guest_id !== undefined ? guestName(data.guest_id) : undefined,
        invoiceDate: stringToGdate(data.invoice_date),
        dueDate: stringToGdate(data.due_date),
        notes: data.notes,
        internalNotes: data.internal_notes,
        folioType: restToEnum(PbFolioType, data.folio_type),
        transactionType: restToEnum(PbTransactionType, data.transaction_type),
        postType: data.post_type,
        departmentCode: data.department_code,
        transactionCode: data.transaction_code,
        roomNumber: data.room_number,
        postingDate: stringToGdate(data.posting_date),
        transactionDate: stringToGdate(data.transaction_date),
        referenceNumber: data.reference_number,
        taxAmount: majorToMoney(data.tax_amount),
        serviceCharge: majorToMoney(data.service_charge),
      },
      requestId: '',
    });
    return ledgerFromPb(res.ledger!);
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function updateCustomerLedger(
  ledgerId: number,
  data: CustomerLedgerUpdateRequest,
): Promise<CustomerLedger> {
  try {
    const paths = Object.entries(data)
      .filter(([k, v]) => v !== undefined && LEDGER_UPDATE_FIELDS.has(k))
      .map(([k]) => k);
    const res = await ledgerClient().updateLedger({
      ledger: {
        $typeName: 'hotel.ledgers.v1.CustomerLedger',
        name: ledgerName(ledgerId),
        companyName: data.company_name ?? '',
        companyRegistrationNumber: data.company_registration_number,
        contactPerson: data.contact_person,
        contactEmail: data.contact_email,
        contactPhone: data.contact_phone,
        billingAddressLine1: data.billing_address_line1,
        billingCity: data.billing_city,
        billingState: data.billing_state,
        billingPostalCode: data.billing_postal_code,
        billingCountry: data.billing_country,
        description: data.description ?? '',
        expenseType: data.expense_type ?? '',
        amount: majorToMoney(data.amount),
        currency: data.currency,
        status: restToEnum(PbLedgerStatus, data.status) ?? PbLedgerStatus.UNSPECIFIED,
        invoiceDate: stringToGdate(data.invoice_date),
        dueDate: stringToGdate(data.due_date),
        notes: data.notes,
        internalNotes: data.internal_notes,
        postType: data.post_type,
        departmentCode: data.department_code,
        transactionCode: data.transaction_code,
        roomNumber: data.room_number,
        referenceNumber: data.reference_number,
        taxAmount: majorToMoney(data.tax_amount),
        serviceCharge: majorToMoney(data.service_charge),
      },
      updateMask: { paths },
      requestId: '',
    });
    return ledgerFromPb(res.ledger!);
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function deleteCustomerLedger(
  ledgerId: number,
): Promise<{ message: string; ledger_id: number }> {
  try {
    const res = await ledgerClient().deleteLedger({
      name: ledgerName(ledgerId),
      requestId: '',
    });
    return {
      message: res.message,
      ledger_id: nameId(res.ledger) || ledgerId,
    };
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function getCustomerLedgerSummary(): Promise<CustomerLedgerSummary> {
  try {
    const res = await ledgerClient().getLedgerSummary({});
    return ledgerSummaryFromPb(res.summary!);
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function getLedgerPayments(ledgerId: number): Promise<CustomerLedgerPayment[]> {
  try {
    const res = await ledgerClient().listLedgerPayments({ name: ledgerName(ledgerId) });
    return res.payments.map(ledgerPaymentFromPb);
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function getLedgerPaymentsBatch(
  ledgerIds: number[],
): Promise<Record<number, CustomerLedgerPayment[]>> {
  const uniqueIds = Array.from(
    new Set(ledgerIds.filter(id => Number.isInteger(id) && id > 0)),
  );
  if (uniqueIds.length === 0) return {};

  const result: Record<number, CustomerLedgerPayment[]> = {};
  try {
    for (let i = 0; i < uniqueIds.length; i += 500) {
      const chunk = uniqueIds.slice(i, i + 500);
      const res = await ledgerClient().getLedgerPaymentsBatch({
        ledgers: chunk.map(ledgerName),
      });
      const byId = new Map<number, CustomerLedgerPayment[]>();
      for (const group of res.groups) {
        byId.set(nameId(group.ledger), group.payments.map(ledgerPaymentFromPb));
      }
      for (const id of chunk) {
        result[id] = byId.get(id) ?? [];
      }
    }
    return result;
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function createLedgerPayment(
  ledgerId: number,
  data: CustomerLedgerPaymentRequest,
): Promise<CustomerLedgerPayment> {
  try {
    const res = await ledgerClient().createLedgerPayment({
      ledger: ledgerName(ledgerId),
      paymentAmount: majorToMoney(data.payment_amount),
      paymentMethod: data.payment_method,
      paymentReference: data.payment_reference,
      receiptNumber: data.receipt_number,
      receiptFileUrl: data.receipt_file_url,
      notes: data.notes,
      paymentDate: data.payment_date,
      idempotencyKey: data.idempotency_key,
    });
    return ledgerPaymentFromPb(res.payment!);
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function createCompanyLedgerPayment(
  data: CompanyLedgerPaymentRequest,
): Promise<CompanyLedgerPaymentResponse> {
  try {
    const res = await ledgerClient().createCompanyLedgerPayment({
      ledgers: data.ledger_ids.map(ledgerName),
      paymentAmount: majorToMoney(data.payment_amount),
      paymentMethod: data.payment_method,
      paymentReference: data.payment_reference,
      receiptNumber: data.receipt_number,
      notes: data.notes,
      paymentDate: data.payment_date,
      idempotencyKey: data.idempotency_key,
    });
    return {
      payments: res.payments.map(ledgerPaymentFromPb),
      payment_amount: moneyToMajor(res.paymentAmount) ?? 0,
    };
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function updateLedgerPayment(
  ledgerId: number,
  paymentId: number,
  data: {
    payment_date: string;
    payment_amount?: number;
    payment_method?: string;
    payment_reference?: string;
    notes?: string;
  },
): Promise<CustomerLedgerPayment> {
  try {
    const res = await ledgerClient().updateLedgerPayment({
      ledger: ledgerName(ledgerId),
      name: `ledgerPayments/${paymentId}`,
      paymentDate: data.payment_date,
      paymentAmount: majorToMoney(data.payment_amount),
      paymentMethod: data.payment_method,
      paymentReference: data.payment_reference,
      notes: data.notes,
      requestId: '',
    });
    return ledgerPaymentFromPb(res.payment!);
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function deleteLedgerPayment(ledgerId: number, paymentId: number): Promise<void> {
  try {
    await ledgerClient().deleteLedgerPayment({
      ledger: ledgerName(ledgerId),
      name: `ledgerPayments/${paymentId}`,
      requestId: '',
    });
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function voidLedger(ledgerId: number, data: LedgerVoidRequest): Promise<CustomerLedger> {
  try {
    const res = await ledgerClient().voidLedger({
      name: ledgerName(ledgerId),
      reason: data.reason,
      requestId: '',
    });
    return ledgerFromPb(res.ledger!);
  } catch (error) {
    if (error instanceof APIError) throw error;
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}

export async function reverseLedger(
  ledgerId: number,
  data: LedgerReversalRequest,
): Promise<CustomerLedger> {
  try {
    const res = await ledgerClient().reverseLedger({
      name: ledgerName(ledgerId),
      reason: data.reason,
      notes: data.notes,
      requestId: '',
    });
    return ledgerFromPb(res.ledger!);
  } catch (error) {
    throw toGrpcError(error, t('generic', undefined, 'errors'));
  }
}
