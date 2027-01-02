import { useEffect, useMemo } from 'react';
import type { SortingState } from '@tanstack/react-table';
import { LedgerService } from '../../../../../api';
import type { BookingWithDetails, Company, CustomerLedger } from '../../../../../types';
import { useLedgersPage } from '../../../hooks/useLedgers';
import { getLedgerUiStatus, isLedgerVoided } from '../helpers';
import type { EntryStatusFilter } from '../types';
import { isPositiveMoney, sumMoney, toMoneyNumber } from '../../../../../utils/money';
import { toHotelDateString } from '../../../../../utils/date';
import { toApiSortParams } from '../../../../../utils/sorting';
import { preloadErpWasm } from '../../../../../wasm/erpWasmRuntime';
import { useErpWasmReady } from '../../../../../hooks/useErpWasmReady';
import { aggregateCustomerLedgersWasm } from '../../../../../wasm/pricingClient';

export type CompanyListFilter = 'all' | 'due' | 'clear';

export interface CompanyLedgerAggregate {
  total: number;
  paid: number;
  due: number;
  pending: number;
  overdue: number;
  count: number;
}

export interface CustomerLedgerSummary {
  total_entries: number;
  total_amount: number;
  total_paid: number;
  total_outstanding: number;
  pending_count: number;
  partial_count: number;
  overdue_count: number;
}

interface UseCustomerLedgerWorkspaceParams {
  ledgers: CustomerLedger[];
  companies: Company[];
  allCompanyBookings: BookingWithDetails[];
  selectedCompanyId: number | null;
  setSelectedCompanyId: (value: number | null) => void;
  companyListSearch: string;
  companyListFilter: CompanyListFilter;
  entriesSearch: string;
  entriesStatusFilter: EntryStatusFilter;
  entriesPage: number;
  entriesPageSize: number;
  entriesSorting: SortingState;
  setEntriesPage: (value: number) => void;
  /**
   * `false` on the phone master→detail layout: "clear the selection" is how
   * the operator gets back to the company list, so the auto-pick below must
   * not instantly undo it. Defaults to `true` (desktop keeps auto-selecting
   * the highest-balance company).
   */
  autoSelect?: boolean;
}

const EMPTY_AGGREGATE: CompanyLedgerAggregate = {
  total: 0,
  paid: 0,
  due: 0,
  pending: 0,
  overdue: 0,
  count: 0,
};

export function useCustomerLedgerWorkspace({
  ledgers,
  companies,
  allCompanyBookings,
  selectedCompanyId,
  setSelectedCompanyId,
  companyListSearch,
  companyListFilter,
  entriesSearch,
  entriesStatusFilter,
  entriesPage,
  entriesPageSize,
  entriesSorting,
  setEntriesPage,
  autoSelect = true,
}: UseCustomerLedgerWorkspaceParams) {
  const wasmReady = useErpWasmReady();

  useEffect(() => {
    void preloadErpWasm();
  }, []);

  const { summary, companyAggregates } = useMemo<{
    summary: CustomerLedgerSummary;
    companyAggregates: Map<string, CompanyLedgerAggregate>;
  }>(() => {
    void wasmReady;
    const wasmResult = aggregateCustomerLedgersWasm({
      ledgers: ledgers.map((ledger) => ({
        id: ledger.id,
        companyName: ledger.company_name,
        amount: toMoneyNumber(ledger.amount),
        paidAmount: toMoneyNumber(ledger.paid_amount),
        balanceDue: toMoneyNumber(ledger.balance_due),
        status: ledger.status,
        dueDate: ledger.due_date ?? null,
        voidAt: ledger.void_at ?? null,
        transactionType: ledger.transaction_type ?? null,
        isReversal: Boolean(ledger.is_reversal),
      })),
      todayYmd: toHotelDateString(new Date()),
    });

    if (wasmResult) {
      const rows = new Map<string, CompanyLedgerAggregate>();
      for (const comp of wasmResult.companyAggregates) {
        rows.set(comp.companyName, {
          total: comp.total,
          paid: comp.paid,
          due: comp.due,
          pending: comp.pending,
          overdue: comp.overdue,
          count: comp.count,
        });
      }
      return {
        summary: {
          total_entries: wasmResult.summary.totalEntries,
          total_amount: wasmResult.summary.totalAmount,
          total_paid: wasmResult.summary.totalPaid,
          total_outstanding: wasmResult.summary.totalOutstanding,
          pending_count: wasmResult.summary.pendingCount,
          partial_count: wasmResult.summary.partialCount,
          overdue_count: wasmResult.summary.overdueCount,
        },
        companyAggregates: rows,
      };
    }

    let total_amount = 0;
    let total_paid = 0;
    let total_outstanding = 0;
    let pending_count = 0;
    let partial_count = 0;
    let overdue_count = 0;

    // Voided ledgers keep their GENERATED balance_due column as-is (voiding
    // never zeroes it), so they must be excluded here to match the backend's
    // own /ledgers/summary (`WHERE status NOT IN ('void')`) and what the Void
    // dialog promises the operator: a voided charge stops counting toward
    // what a company owes.
    const activeLedgers = ledgers.filter((ledger) => !isLedgerVoided(ledger));
    const isCreditOrReversal = (ledger: CustomerLedger) => {
      const tx = ledger.transaction_type?.trim();
      return Boolean(ledger.is_reversal) || tx === 'credit' || tx === 'reversal' || tx === 'credit_note' || tx === 'CR';
    };

    activeLedgers.forEach((ledger) => {
      const sign = isCreditOrReversal(ledger);
      const rawAmt = toMoneyNumber(ledger.amount);
      const rawPaid = toMoneyNumber(ledger.paid_amount);
      const rawBal = toMoneyNumber(ledger.balance_due);
      const amount = sign && rawAmt > 0 ? -rawAmt : rawAmt;
      const paid = sign && rawPaid > 0 ? -rawPaid : rawPaid;
      const balance = sign && rawBal > 0 ? -rawBal : rawBal;
      total_amount = sumMoney([total_amount, amount]);
      total_paid = sumMoney([total_paid, paid]);
      total_outstanding = sumMoney([total_outstanding, balance]);
      if (!sign && isPositiveMoney(balance)) {
        if (ledger.status === 'pending') pending_count += 1;
        else if (ledger.status === 'partial') partial_count += 1;
        else if (ledger.status === 'overdue') overdue_count += 1;
      }
    });

    const rows = new Map<string, CompanyLedgerAggregate>();
    activeLedgers.forEach((ledger) => {
      const current = rows.get(ledger.company_name) || { ...EMPTY_AGGREGATE };
      const uiStatus = getLedgerUiStatus(ledger);
      const sign = isCreditOrReversal(ledger);
      const rawAmt = toMoneyNumber(ledger.amount);
      const rawPaid = toMoneyNumber(ledger.paid_amount);
      const rawBal = toMoneyNumber(ledger.balance_due);
      const amount = sign && rawAmt > 0 ? -rawAmt : rawAmt;
      const paid = sign && rawPaid > 0 ? -rawPaid : rawPaid;
      const balance = sign && rawBal > 0 ? -rawBal : rawBal;
      current.total = sumMoney([current.total, amount]);
      current.paid = sumMoney([current.paid, paid]);
      current.due = sumMoney([current.due, balance]);
      current.count += 1;
      if (!sign && isPositiveMoney(balance)) {
        current.pending += 1;
        if (uiStatus === 'overdue') current.overdue = sumMoney([current.overdue, balance]);
      }
      rows.set(ledger.company_name, current);
    });

    return {
      summary: {
        total_entries: activeLedgers.length,
        total_amount,
        total_paid,
        total_outstanding,
        pending_count,
        partial_count,
        overdue_count,
      },
      companyAggregates: rows,
    };
  }, [ledgers, wasmReady]);

  const companyListRows = useMemo(() => {
    const q = companyListSearch.trim().toLowerCase();
    return companies
      .map((company) => ({ c: company, agg: companyAggregates.get(company.company_name) || EMPTY_AGGREGATE }))
      .filter(({ c, agg }) => {
        if (companyListFilter === 'due' && !isPositiveMoney(agg.due)) return false;
        if (companyListFilter === 'clear' && isPositiveMoney(agg.due)) return false;
        if (!q) return true;
        return (
          c.company_name.toLowerCase().includes(q) ||
          (c.contact_phone || '').toLowerCase().includes(q) ||
          (c.contact_person || '').toLowerCase().includes(q)
        );
      })
      .sort((a, b) => b.agg.due - a.agg.due);
  }, [companies, companyAggregates, companyListSearch, companyListFilter]);

  const dueCount = useMemo(
    () => companies.filter((company) => isPositiveMoney(companyAggregates.get(company.company_name)?.due || 0)).length,
    [companies, companyAggregates],
  );
  const clearCount = companies.length - dueCount;

  useEffect(() => {
    if (autoSelect && !selectedCompanyId && companies.length > 0) {
      const sorted = [...companies].sort((a, b) => {
        const aDue = companyAggregates.get(a.company_name)?.due || 0;
        const bDue = companyAggregates.get(b.company_name)?.due || 0;
        return bDue - aDue;
      });
      setSelectedCompanyId(sorted[0].id);
    }
  }, [companies, companyAggregates, selectedCompanyId, setSelectedCompanyId, autoSelect]);

  const activeCompany = useMemo(
    () => companies.find((company) => company.id === selectedCompanyId) || null,
    [companies, selectedCompanyId],
  );

  const activeAgg = activeCompany
    ? companyAggregates.get(activeCompany.company_name) || EMPTY_AGGREGATE
    : EMPTY_AGGREGATE;

  const activeBookingsForCompany = useMemo(
    () => (activeCompany ? allCompanyBookings.filter((booking) => booking.company_id === activeCompany.id) : []),
    [allCompanyBookings, activeCompany],
  );

  const activeCompanyAllEntries = useMemo(() => {
    if (!activeCompany) return [] as CustomerLedger[];
    return ledgers.filter((ledger) => ledger.company_name === activeCompany.company_name);
  }, [ledgers, activeCompany]);

  const activeLedgerPageParams = useMemo(() => {
    if (!activeCompany) return undefined;

    const params: Parameters<typeof LedgerService.getLedgersPage>[0] = {
      company_name: activeCompany.company_name,
      page: entriesPage + 1,
      page_size: entriesPageSize,
      ...toApiSortParams(entriesSorting),
    };
    const q = entriesSearch.trim();
    if (q) params.search = q;

    if (entriesStatusFilter === 'uninvoiced') params.invoice_state = 'uninvoiced';
    else if (entriesStatusFilter === 'outstanding') params.balance_state = 'outstanding';
    else if (entriesStatusFilter === 'invoiced') params.invoice_state = 'invoiced';
    else if (entriesStatusFilter !== 'all') params.ui_status = entriesStatusFilter;

    return params;
  }, [activeCompany, entriesPage, entriesPageSize, entriesSearch, entriesSorting, entriesStatusFilter]);

  const activeLedgerPageQuery = useLedgersPage(activeLedgerPageParams, Boolean(activeCompany));

  useEffect(() => {
    setEntriesPage(0);
  }, [activeCompany?.company_name, entriesSearch, entriesStatusFilter, setEntriesPage]);

  const activeCompanyEntries = useMemo(() => {
    if (!activeCompany) return [] as CustomerLedger[];
    return activeLedgerPageQuery.data?.data ?? [];
  }, [activeCompany, activeLedgerPageQuery.data]);

  const activeCompanyEntriesTotal = activeLedgerPageQuery.data?.total ?? 0;
  const activeCompanyEntriesLoading = activeLedgerPageQuery.isLoading || activeLedgerPageQuery.isFetching;

  const paidEntriesCount = useMemo(
    () =>
      activeCompany
        ? ledgers.filter((ledger) => ledger.company_name === activeCompany.company_name && getLedgerUiStatus(ledger) === 'paid').length
        : 0,
    [ledgers, activeCompany],
  );

  return {
    summary,
    companyAggregates,
    companyListRows,
    dueCount,
    clearCount,
    activeCompany,
    activeAgg,
    activeBookingsForCompany,
    activeCompanyAllEntries,
    activeCompanyEntries,
    activeCompanyEntriesTotal,
    activeCompanyEntriesLoading,
    paidEntriesCount,
  };
}
