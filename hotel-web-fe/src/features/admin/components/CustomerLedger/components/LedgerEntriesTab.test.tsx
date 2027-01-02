import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { CustomerLedger } from '../../../../../types';
import LedgerEntriesTab from './LedgerEntriesTab';
import { expectNoCriticalAxeViolations } from '../../../../../test/axe';

const ledgerEntry = (overrides: Partial<CustomerLedger> = {}): CustomerLedger =>
  ({
    id: 101,
    company_name: 'Acme Travel',
    company_registration_number: null,
    contact_person: null,
    contact_email: null,
    contact_phone: null,
    billing_address_line1: null,
    billing_city: null,
    billing_state: null,
    billing_postal_code: null,
    billing_country: null,
    description: 'Corporate retreat deposit',
    expense_type: 'Accommodation',
    amount: 500,
    paid_amount: 100,
    balance_due: 400,
    currency: 'MYR',
    status: 'partially_paid',
    payment_method: null,
    payment_date: null,
    posting_date: '2026-11-01',
    due_date: '2026-11-30',
    invoice_number: 'INV-101',
    folio_number: 'FOL-101',
    folio_type: 'master',
    room_number: '301',
    booking_id: null,
    guest_id: null,
    notes: null,
    internal_notes: null,
    created_by: null,
    updated_by: null,
    created_at: '2026-11-01T08:00:00Z',
    updated_at: '2026-11-01T08:00:00Z',
    ...overrides,
  }) as CustomerLedger;

const baseProps = (): React.ComponentProps<typeof LedgerEntriesTab> => ({
  search: '',
  onSearchChange: vi.fn(),
  statusFilter: 'all',
  onStatusFilterChange: vi.fn(),
  loading: false,
  entries: [ledgerEntry()],
  entryCount: 1,
  payments: { 101: [{ id: 1, ledger_id: 101, receipt_number: 'RCP-77' }] as never },
  total: 1,
  page: 0,
  onPageChange: vi.fn(),
  pageSize: 25,
  onPageSizeChange: vi.fn(),
  sorting: [{ id: 'created_at', desc: true }],
  onSortingChange: vi.fn(),
  defaultSorting: [{ id: 'created_at', desc: true }],
  loadingInvoice: false,
  onRecordPayment: vi.fn(),
  onViewInvoice: vi.fn(),
  onEdit: vi.fn(),
  onPrintReceipt: vi.fn(),
  onVoid: vi.fn(),
  formatCurrency: (v: number) => `RM${v.toFixed(2)}`,
});

describe('LedgerEntriesTab', () => {
  afterEach(cleanup);

  it('renders ledger entries inside DataTable and triggers row actions', async () => {
    const props = baseProps();
    const { container } = render(<LedgerEntriesTab {...props} />);

    expect(screen.getByText('Corporate retreat deposit')).toBeTruthy();
    expect(screen.getByText(/FOL-101.*Room 301.*RCP-77/)).toBeTruthy();
    expect(screen.getByText('RM500.00')).toBeTruthy();
    expect(screen.getByText('RM400.00')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Record Payment' }));
    expect(props.onRecordPayment).toHaveBeenCalledWith(props.entries[0]);

    fireEvent.click(screen.getByRole('button', { name: 'Edit entry' }));
    expect(props.onEdit).toHaveBeenCalledWith(props.entries[0]);

    await expectNoCriticalAxeViolations(container);
  });

  it('shows empty message when no entries match filter', () => {
    const props = { ...baseProps(), entries: [], entryCount: 3, total: 0 };
    render(<LedgerEntriesTab {...props} />);
    expect(screen.getByText('No entries match this filter.')).toBeTruthy();
  });
});
