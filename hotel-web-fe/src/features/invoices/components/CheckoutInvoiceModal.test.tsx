import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { configure } from '@testing-library/dom';

// All three idempotency suites below now run under fake timers with automatic
// advancement, so their waitFor windows no longer race wall-clock time. The
// raised async-util timeout stays as a cheap safety net for the remaining
// render-heavy waits in this file.
configure({ asyncUtilTimeout: 10_000 });
vi.setConfig({ testTimeout: 30_000 });
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ReactNode } from 'react';

import type { BookingWithDetails, CustomerLedger } from '../../../types';
import type { CheckoutPaymentRecord } from '../types';

const mocks = vi.hoisted(() => ({
  recordPayment: vi.fn(),
  createLedgerPayment: vi.fn(),
  updatePayment: vi.fn(),
  voidPayment: vi.fn(),
  getVoidPreview: vi.fn(),
  adjustPaymentDate: vi.fn(),
  revertDepositRefund: vi.fn(),
  revertDepositVoid: vi.fn(),
  hasPermission: vi.fn(),
  setPayments: vi.fn(),
  reloadPayments: vi.fn(),
  updateBooking: vi.fn(),
  getBookingById: vi.fn(),
  refundDeposit: vi.fn(),
  forfeitDeposit: vi.fn(),
  setDepositRefunded: vi.fn(),
  fetchBookingGroup: vi.fn(),
  payBookingGroup: vi.fn(),
  paymentMethods: ['Cash', 'Bank Transfer'] as string[],
  payments: [] as CheckoutPaymentRecord[],
  paymentsLoadError: false,
  editableDailyRates: {} as Record<string, number>,
  setEditableDailyRates: vi.fn(),
}));

// Group receipt has its own test; keep this file free of its group lookup.
vi.mock('./GroupReceiptButton', () => ({ default: () => null }));

vi.mock('../../../hooks/useCurrency', () => ({
  useCurrency: () => ({ format: (amount: number) => `RM${Number(amount).toFixed(2)}`, symbol: 'RM' }),
}));

vi.mock('../../../api', () => ({
  BookingsService: {
    updateBooking: (...args: unknown[]) => mocks.updateBooking(...args),
    getBookingById: (...args: unknown[]) => mocks.getBookingById(...args),
  },
}));

vi.mock('../../../api/invoices.service', () => ({
  InvoicesService: {
    recordPayment: (...args: unknown[]) => mocks.recordPayment(...args),
    updatePayment: (...args: unknown[]) => mocks.updatePayment(...args),
    voidPayment: (...args: unknown[]) => mocks.voidPayment(...args),
    getVoidPreview: (...args: unknown[]) => mocks.getVoidPreview(...args),
    adjustPaymentDate: (...args: unknown[]) => mocks.adjustPaymentDate(...args),
    refundDeposit: (...args: unknown[]) => mocks.refundDeposit(...args),
    forfeitDeposit: (...args: unknown[]) => mocks.forfeitDeposit(...args),
    revertDepositRefund: (...args: unknown[]) => mocks.revertDepositRefund(...args),
    revertDepositVoid: (...args: unknown[]) => mocks.revertDepositVoid(...args),
  },
}));

vi.mock('../../../auth/AuthContext', () => ({
  useAuth: () => ({ hasPermission: mocks.hasPermission }),
}));

vi.mock('../../../api/ledger.service', () => ({
  LedgerService: {
    createLedgerPayment: (...args: unknown[]) => mocks.createLedgerPayment(...args),
    updateLedgerPayment: vi.fn(),
    deleteLedgerPayment: vi.fn(),
  },
}));

vi.mock('../hooks/useCheckoutInvoiceData', () => ({
  useCheckoutInvoiceData: () => ({
    hotelSettings: {
      service_tax_rate: 0,
      tourism_tax_rate: 0,
      payment_methods: mocks.paymentMethods,
    },
    roomPrice: 100,
    guestCompanyName: '',
    guestAddress: '',
    guestPhone: '',
    guestIcNumber: '',
    payments: mocks.payments,
    paymentsLoaded: !mocks.paymentsLoadError,
    paymentsLoadError: mocks.paymentsLoadError,
    setPayments: (...args: unknown[]) => mocks.setPayments(...args),
    depositRefunded: false,
    setDepositRefunded: (...args: unknown[]) => mocks.setDepositRefunded(...args),
    editableDailyRates: mocks.editableDailyRates,
    setEditableDailyRates: (...args: unknown[]) => mocks.setEditableDailyRates(...args),
    reloadPayments: (...args: unknown[]) => mocks.reloadPayments(...args),
  }),
}));

vi.mock('./CheckoutInvoicePrintView', () => ({ default: () => null }));

vi.mock('../../bookings/api', () => ({
  fetchBookingGroup: (...args: unknown[]) => mocks.fetchBookingGroup(...args),
  payBookingGroup: (...args: unknown[]) => mocks.payBookingGroup(...args),
}));

import CheckoutInvoiceModal from './CheckoutInvoiceModal';
import { APIError } from '../../../api/client';
import { ConfirmProvider } from '../../../components/common/ConfirmProvider';
import { expectNoCriticalAxeViolations } from '../../../test/axe';

const booking: BookingWithDetails = {
  id: '42',
  booking_number: 'BK-42',
  folio_number: 'F-42',
  guest_id: '7',
  guest_name: 'Jane Doe',
  room_id: '101',
  room_number: '101',
  room_type: 'Deluxe',
  check_in_date: '2026-08-01T00:00:00.000Z',
  check_out_date: '2026-08-02T00:00:00.000Z',
  total_amount: 100,
  price_per_night: 100,
  status: 'checked_in',
  payment_status: 'unpaid',
  balance_due: 100,
  payment_method: 'Cash',
  deposit_paid: false,
  deposit_amount: 0,
} as BookingWithDetails;

const ledger: CustomerLedger = {
  id: 9,
  company_name: 'Acme Corp',
  description: 'Room charge',
  expense_type: 'room',
  amount: 100,
  status: 'pending',
  paid_amount: 0,
  balance_due: 100,
  created_at: '2026-08-01T00:00:00.000Z',
  updated_at: '2026-08-01T00:00:00.000Z',
};

function renderModal(
  ledgerView = false,
  overrides: Partial<BookingWithDetails> = {},
  modalProps: {
    readOnly?: boolean;
    onConfirmCheckout?: (lateCheckoutData?: { penalty: number; notes: string }, paymentMethod?: string) => Promise<void>;
  } = {},
) {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  const nextBooking = { ...booking, ...overrides };
  // ConfirmProvider: the modal calls useConfirm() for its delete/revert prompts.
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={queryClient}>
      <ConfirmProvider>{children}</ConfirmProvider>
    </QueryClientProvider>
  );
  const view = render(
    <CheckoutInvoiceModal
      open
      onClose={vi.fn()}
      booking={nextBooking}
      ledger={ledgerView ? ledger : null}
      readOnly={modalProps.readOnly}
      onConfirmCheckout={modalProps.onConfirmCheckout}
    />,
    { wrapper },
  );
  return {
    ...view,
    rerenderModal: (nextOverrides: Partial<BookingWithDetails> = {}) =>
      view.rerender(
        <CheckoutInvoiceModal
          open
          onClose={vi.fn()}
          booking={{ ...booking, ...nextOverrides }}
          ledger={ledgerView ? ledger : null}
          readOnly={modalProps.readOnly}
          onConfirmCheckout={modalProps.onConfirmCheckout}
        />,
      ),
  };
}

async function paymentDialog() {
  const dialog = await screen.findByRole('dialog');
  await waitFor(() => expect(within(dialog).getByRole('button', { name: 'Record Payment' })).toBeDefined());
  return dialog;
}

// Guided deposit resolution: the pending card offers three radio-style
// options (refund / forfeit / cancel uncollected) and mounts only the
// selected option's form.
// The refund note is mandatory — fill it inside the deposit resolution area
// (the record-payment form's own Notes field stays mounted in its Collapse).
function fillRefundNote(dialog: HTMLElement, note = 'returned at checkout') {
  const depositArea = within(dialog).getByRole('radiogroup').parentElement as HTMLElement;
  fireEvent.change(within(depositArea).getByLabelText(/^Note \(required\)/i), {
    target: { value: note },
  });
}

// Reason dialogs (void / revert refund / restore deposit) refuse to submit
// until a reason of at least three characters is typed.
async function submitReasonDialog(name: string, confirmText: string, reason: string) {
  const reasonDialog = await screen.findByRole('dialog', { name });
  const confirmButton = within(reasonDialog).getByRole('button', { name: confirmText }) as HTMLButtonElement;
  expect(confirmButton.disabled).toBe(true);
  fireEvent.change(within(reasonDialog).getByTestId('reason-dialog-input'), { target: { value: 'no' } });
  expect(confirmButton.disabled).toBe(true);
  fireEvent.change(within(reasonDialog).getByTestId('reason-dialog-input'), { target: { value: reason } });
  expect(confirmButton.disabled).toBe(false);
  fireEvent.click(confirmButton);
}

function selectResolutionOption(dialog: HTMLElement, name: RegExp) {
  fireEvent.click(within(dialog).getByRole('radio', { name }));
}

async function selectComboboxOption(combobox: HTMLElement, optionName: string) {
  fireEvent.mouseDown(combobox);
  fireEvent.click(await screen.findByRole('option', { name: optionName }));
}

describe('CheckoutInvoiceModal group payment', () => {
  beforeEach(() => {
    mocks.payments = [];
    mocks.paymentsLoadError = false;
    mocks.editableDailyRates = {};
    mocks.setEditableDailyRates.mockReset();
    mocks.paymentMethods = ['Cash', 'Bank Transfer'];
    mocks.hasPermission.mockImplementation((p: string) => p === 'payments:create' || p === 'payments:delete');
    mocks.fetchBookingGroup.mockReset();
    mocks.payBookingGroup.mockReset();
    mocks.updateBooking.mockReset();
    mocks.getBookingById.mockReset().mockResolvedValue(null);
    mocks.recordPayment.mockReset();
    mocks.voidPayment.mockReset();
    mocks.getVoidPreview.mockReset().mockResolvedValue(null);
    mocks.reloadPayments.mockReset().mockResolvedValue(undefined);
  });

  afterEach(() => {
    mocks.payments = [];
    mocks.paymentsLoadError = false;
    mocks.editableDailyRates = {};
    mocks.paymentMethods = ['Cash', 'Bank Transfer'];
    mocks.hasPermission.mockReset();
    cleanup();
  });

  it('records a group payment directly inside the checkout modal when one room owes a balance', async () => {
    mocks.fetchBookingGroup.mockResolvedValue({
      group: {
        id: 7,
        group_number: 'GRP-20261214-b1793bdc',
        status: 'active',
        payment_status: 'partial',
        room_count: 2,
        total_amount: '210.00',
      },
      rooms: [
        {
          booking_id: 42,
          booking_number: 'BK-42',
          room_number: '107',
          room_type_name: 'Deluxe King',
          adults: 2,
          children: 0,
          extra_bed_count: 0,
          status: 'checked_in',
          payment_status: 'unpaid',
          balance_due: '100.00',
          total_amount: '100.00',
        },
        {
          booking_id: 43,
          booking_number: 'BK-43',
          room_number: '108',
          room_type_name: 'Deluxe King',
          adults: 2,
          children: 0,
          extra_bed_count: 0,
          status: 'checked_in',
          payment_status: 'paid',
          balance_due: '0.00',
          total_amount: '110.00',
        },
      ],
      remaining_balance: '100.00',
    });
    mocks.payBookingGroup.mockResolvedValue({ amount: '100.00' });

    renderModal(false, { group_number: 'GRP-20261214-b1793bdc' });
    const dialog = await screen.findByRole('dialog');

    expect(
      await within(dialog).findByText(
        /Group booking GRP-20261214-b1793bdc — recording payment here settles the remaining balance of RM100\.00\./i,
      ),
    ).toBeDefined();

    const amountInput = within(dialog).getByLabelText('Amount') as HTMLInputElement;
    expect(amountInput.disabled).toBe(true);
    expect(amountInput.value).toBe('100.00');

    await selectComboboxOption(within(dialog).getByRole('combobox'), 'Debit Card');
    fireEvent.change(within(dialog).getByLabelText('Reference (Optional)'), {
      target: { value: 'AUTH-105' },
    });
    fireEvent.change(within(dialog).getByLabelText('Notes (Optional)'), {
      target: { value: 'Replacement card charge' },
    });

    const submitButton = within(dialog).getByRole('button', {
      name: 'Record Group Payment (RM100.00)',
    }) as HTMLButtonElement;
    await waitFor(() => expect(submitButton.disabled).toBe(false));
    fireEvent.click(submitButton);

    await waitFor(() =>
      expect(mocks.payBookingGroup).toHaveBeenCalledWith('42', {
        payment_method: 'Debit Card',
        transaction_reference: 'AUTH-105',
        notes: 'Replacement card charge',
        expected_amount: '100.00',
      }),
    );
    expect(mocks.recordPayment).not.toHaveBeenCalled();
    expect(mocks.reloadPayments).toHaveBeenCalled();
  });

  it('shows the combined balance and room list when multiple group rooms are unpaid', async () => {
    mocks.fetchBookingGroup.mockResolvedValue({
      group: {
        id: 8,
        group_number: 'GBK-8',
        status: 'active',
        payment_status: 'unpaid',
        room_count: 2,
        total_amount: '250.00',
      },
      rooms: [
        {
          booking_id: 42,
          booking_number: 'BK-42',
          room_number: '101',
          adults: 2,
          children: 0,
          extra_bed_count: 0,
          status: 'checked_in',
          payment_status: 'unpaid',
          balance_due: '100.00',
          total_amount: '100.00',
        },
        {
          booking_id: 44,
          booking_number: 'BK-44',
          room_number: '102',
          adults: 2,
          children: 0,
          extra_bed_count: 0,
          status: 'checked_in',
          payment_status: 'unpaid',
          balance_due: '150.00',
          total_amount: '150.00',
        },
      ],
      remaining_balance: '250.00',
    });

    renderModal(false, { group_number: 'GBK-8' });
    const dialog = await screen.findByRole('dialog');

    expect(
      await within(dialog).findByText(
        /Group booking GBK-8 — recording payment here settles all 2 unpaid rooms together \(RM250\.00 total\)\./i,
      ),
    ).toBeDefined();
    expect(within(dialog).getByText(/Room 101 \(RM100\.00\) · Room 102 \(RM150\.00\)/)).toBeDefined();
    expect(
      within(dialog).getByRole('button', { name: 'Record Group Payment (RM250.00)' }),
    ).toBeDefined();
  });

  it('blocks group desk payment when a bank transfer claim is pending confirmation', async () => {
    mocks.fetchBookingGroup.mockResolvedValue({
      group: {
        id: 9,
        group_number: 'GBK-9',
        status: 'active',
        payment_status: 'unpaid',
        room_count: 2,
        total_amount: '200.00',
      },
      rooms: [
        {
          booking_id: 42,
          booking_number: 'BK-42',
          room_number: '101',
          adults: 2,
          children: 0,
          extra_bed_count: 0,
          status: 'pending_confirmation',
          payment_status: 'unpaid',
          balance_due: '100.00',
          total_amount: '100.00',
        },
        {
          booking_id: 45,
          booking_number: 'BK-45',
          room_number: '102',
          adults: 2,
          children: 0,
          extra_bed_count: 0,
          status: 'pending_confirmation',
          payment_status: 'unpaid',
          balance_due: '100.00',
          total_amount: '100.00',
        },
      ],
      remaining_balance: '200.00',
    });

    renderModal(false, { group_number: 'GBK-9' });
    const dialog = await screen.findByRole('dialog');

    expect(
      await within(dialog).findByText(/A bank transfer claim for this group is pending review/i),
    ).toBeDefined();
    const submitButton = within(dialog).getByRole('button', {
      name: 'Record Group Payment (RM200.00)',
    }) as HTMLButtonElement;
    expect(submitButton.disabled).toBe(true);
  });

  it('displays the API error inside the modal and keeps the form open when group payment fails', async () => {
    mocks.fetchBookingGroup.mockResolvedValue({
      group: {
        id: 10,
        group_number: 'GBK-10',
        status: 'active',
        payment_status: 'unpaid',
        room_count: 1,
        total_amount: '100.00',
      },
      rooms: [
        {
          booking_id: 42,
          booking_number: 'BK-42',
          room_number: '101',
          adults: 2,
          children: 0,
          extra_bed_count: 0,
          status: 'checked_in',
          payment_status: 'unpaid',
          balance_due: '100.00',
          total_amount: '100.00',
        },
      ],
      remaining_balance: '100.00',
    });
    mocks.payBookingGroup.mockRejectedValue(new APIError('Transaction reference already recorded', 409));

    renderModal(false, { group_number: 'GBK-10' });
    const dialog = await screen.findByRole('dialog');

    const submitButton = (await within(dialog).findByRole('button', {
      name: 'Record Group Payment (RM100.00)',
    })) as HTMLButtonElement;
    await waitFor(() => expect(submitButton.disabled).toBe(false));
    fireEvent.click(submitButton);

    expect(await within(dialog).findByText('Transaction reference already recorded')).toBeDefined();
    expect(within(dialog).getByLabelText('Amount')).toBeDefined();
  });

  it('voids RM210 Master-Card, edits rate RM210->RM105, collects replacement RM105 Master-Card, and unlocks checkout end-to-end', async () => {
    mocks.paymentMethods = ['Cash', 'Master-Card', 'Bank Transfer'];
    mocks.hasPermission.mockImplementation((p: string) =>
      p === 'payments:create' || p === 'payments:delete' || p === 'bookings:update',
    );
    mocks.payments = [
      { id: 501, payment_status: 'completed', total_amount: 210, payment_method: 'Master-Card', payment_type: 'booking' },
    ];
    mocks.editableDailyRates = { '2026-08-01': 210 };
    mocks.setEditableDailyRates.mockImplementation(
      (next: Record<string, number> | ((prev: Record<string, number>) => Record<string, number>)) => {
        mocks.editableDailyRates = typeof next === 'function' ? next(mocks.editableDailyRates) : next;
      },
    );
    mocks.voidPayment.mockResolvedValue({ success: true });
    mocks.updateBooking.mockResolvedValue({
      ...booking,
      group_number: 'GRP-20261214-b1793bdc',
      total_amount: 105,
      price_per_night: 105,
      balance_due: 105,
      payment_method: 'Master-Card',
    });
    mocks.payBookingGroup.mockResolvedValue({ amount: '105.00' });
    const onConfirmCheckout = vi.fn().mockResolvedValue(undefined);
    let reloadCount = 0;
    let currentBookingState: BookingWithDetails = {
      ...booking,
      group_number: 'GRP-20261214-b1793bdc',
      total_amount: 210,
      price_per_night: 210,
      balance_due: 0,
      payment_method: 'Master-Card',
    } as BookingWithDetails;
    mocks.getBookingById.mockImplementation(async () => currentBookingState);
    mocks.fetchBookingGroup
      .mockResolvedValueOnce({
        group: {
          id: 11,
          group_number: 'GRP-20261214-b1793bdc',
          status: 'active',
          payment_status: 'paid',
          room_count: 2,
          total_amount: '410.00',
        },
        rooms: [
          {
            booking_id: 42,
            booking_number: 'BK-42',
            room_number: '107',
            adults: 2,
            children: 0,
            extra_bed_count: 0,
            status: 'checked_in',
            payment_status: 'paid',
            balance_due: '0.00',
            total_amount: '210.00',
          },
          {
            booking_id: 43,
            booking_number: 'BK-43',
            room_number: '108',
            adults: 2,
            children: 0,
            extra_bed_count: 0,
            status: 'checked_in',
            payment_status: 'paid',
            balance_due: '0.00',
            total_amount: '200.00',
          },
        ],
        remaining_balance: '0.00',
      })
      .mockResolvedValueOnce({
        group: {
          id: 11,
          group_number: 'GRP-20261214-b1793bdc',
          status: 'active',
          payment_status: 'partial',
          room_count: 2,
          total_amount: '410.00',
        },
        rooms: [
          {
            booking_id: 42,
            booking_number: 'BK-42',
            room_number: '107',
            adults: 2,
            children: 0,
            extra_bed_count: 0,
            status: 'checked_in',
            payment_status: 'unpaid',
            balance_due: '210.00',
            total_amount: '210.00',
          },
          {
            booking_id: 43,
            booking_number: 'BK-43',
            room_number: '108',
            adults: 2,
            children: 0,
            extra_bed_count: 0,
            status: 'checked_in',
            payment_status: 'paid',
            balance_due: '0.00',
            total_amount: '200.00',
          },
        ],
        remaining_balance: '210.00',
      })
      .mockResolvedValueOnce({
        group: {
          id: 11,
          group_number: 'GRP-20261214-b1793bdc',
          status: 'active',
          payment_status: 'partial',
          room_count: 2,
          total_amount: '305.00',
        },
        rooms: [
          {
            booking_id: 42,
            booking_number: 'BK-42',
            room_number: '107',
            adults: 2,
            children: 0,
            extra_bed_count: 0,
            status: 'checked_in',
            payment_status: 'unpaid',
            balance_due: '105.00',
            total_amount: '105.00',
          },
          {
            booking_id: 43,
            booking_number: 'BK-43',
            room_number: '108',
            adults: 2,
            children: 0,
            extra_bed_count: 0,
            status: 'checked_in',
            payment_status: 'paid',
            balance_due: '0.00',
            total_amount: '200.00',
          },
        ],
        remaining_balance: '105.00',
      })
      .mockResolvedValue({
        group: {
          id: 11,
          group_number: 'GRP-20261214-b1793bdc',
          status: 'active',
          payment_status: 'paid',
          room_count: 2,
          total_amount: '305.00',
        },
        rooms: [
          {
            booking_id: 42,
            booking_number: 'BK-42',
            room_number: '107',
            adults: 2,
            children: 0,
            extra_bed_count: 0,
            status: 'checked_in',
            payment_status: 'paid',
            balance_due: '0.00',
            total_amount: '105.00',
          },
          {
            booking_id: 43,
            booking_number: 'BK-43',
            room_number: '108',
            adults: 2,
            children: 0,
            extra_bed_count: 0,
            status: 'checked_in',
            payment_status: 'paid',
            balance_due: '0.00',
            total_amount: '200.00',
          },
        ],
        remaining_balance: '0.00',
      });

    const modal = renderModal(false, currentBookingState, { onConfirmCheckout });
    mocks.reloadPayments.mockImplementation(async () => {
      reloadCount += 1;
      if (reloadCount === 1) {
        mocks.payments = mocks.payments.map((p) =>
          p.id === 501 ? { ...p, payment_status: 'void', void_reason: 'DOUBLE ROOM RATE, ACTUAL RATE RM105' } : p,
        );
      } else {
        mocks.payments = [
          ...mocks.payments,
          { id: 502, payment_status: 'completed', total_amount: 105, payment_method: 'Master-Card', payment_type: 'booking' },
        ];
      }
      modal.rerenderModal({
        ...currentBookingState,
        balance_due: reloadCount === 1 ? currentBookingState.total_amount : 0,
      });
    });

    const dialog = await screen.findByRole('dialog');

    fireEvent.click(await within(dialog).findByRole('button', { name: 'Void payment' }));
    await submitReasonDialog('Void payment', 'Void payment', 'DOUBLE ROOM RATE, ACTUAL RATE RM105');

    await waitFor(() => expect(mocks.voidPayment).toHaveBeenCalledWith(501, 'DOUBLE ROOM RATE, ACTUAL RATE RM105'));

    // Edit daily rate from RM210 down to RM105 and save.
    fireEvent.click(await within(dialog).findByRole('button', { name: 'Edit Rates' }));
    const rateInput = within(dialog).getByRole('spinbutton') as HTMLInputElement;
    fireEvent.change(rateInput, { target: { value: '105' } });
    fireEvent.blur(rateInput);
    currentBookingState = {
      ...currentBookingState,
      total_amount: 105,
      price_per_night: 105,
      balance_due: 105,
    } as BookingWithDetails;
    fireEvent.click(within(dialog).getByRole('button', { name: 'Save Rates' }));
    await waitFor(() => expect(mocks.updateBooking).toHaveBeenCalledWith('42', {
      daily_rates: { '2026-08-01': 105 },
      room_rate_override: 105,
    }));

    const proceedBeforeRepay = (await within(dialog).findByRole('button', { name: 'Proceed to Checkout' })) as HTMLButtonElement;
    await waitFor(() => expect(proceedBeforeRepay.disabled).toBe(true));

    const submitButton = (await within(dialog).findByRole('button', {
      name: 'Record Group Payment (RM105.00)',
    })) as HTMLButtonElement;
    await waitFor(() => expect(submitButton.disabled).toBe(false));
    fireEvent.click(submitButton);

    await waitFor(() =>
      expect(mocks.payBookingGroup).toHaveBeenCalledWith('42', {
        payment_method: 'Master-Card',
        transaction_reference: null,
        notes: null,
        expected_amount: '105.00',
      }),
    );

    const proceedAfterRepay = within(dialog).getByRole('button', { name: 'Proceed to Checkout' }) as HTMLButtonElement;
    await waitFor(() => expect(proceedAfterRepay.disabled).toBe(false));
    fireEvent.click(proceedAfterRepay);
    fireEvent.click(await within(dialog).findByRole('button', { name: 'Confirm Checkout' }));
    await waitFor(() => expect(onConfirmCheckout).toHaveBeenCalledWith(undefined, 'Master-Card'));
  });

  it('refreshes live booking details after a 409 conflict so external RM210->RM105 edits still unlock checkout', async () => {
    let liveTotal = 210;
    mocks.getBookingById.mockImplementation(async () => ({
      ...booking,
      group_number: 'GBK-LIVE',
      total_amount: liveTotal,
      price_per_night: liveTotal,
      balance_due: liveTotal,
    }));
    mocks.fetchBookingGroup
      .mockResolvedValueOnce({
        group: { id: 20, group_number: 'GBK-LIVE', status: 'active', payment_status: 'unpaid', room_count: 1, total_amount: '210.00' },
        rooms: [{
          booking_id: 42,
          booking_number: 'BK-42',
          room_number: '107',
          adults: 2,
          children: 0,
          extra_bed_count: 0,
          status: 'checked_in',
          payment_status: 'unpaid',
          balance_due: '210.00',
          total_amount: '210.00',
        }],
        remaining_balance: '210.00',
      })
      .mockResolvedValueOnce({
        group: { id: 20, group_number: 'GBK-LIVE', status: 'active', payment_status: 'unpaid', room_count: 1, total_amount: '105.00' },
        rooms: [{
          booking_id: 42,
          booking_number: 'BK-42',
          room_number: '107',
          adults: 2,
          children: 0,
          extra_bed_count: 0,
          status: 'checked_in',
          payment_status: 'unpaid',
          balance_due: '105.00',
          total_amount: '105.00',
        }],
        remaining_balance: '105.00',
      })
      .mockResolvedValueOnce({
        group: { id: 20, group_number: 'GBK-LIVE', status: 'active', payment_status: 'paid', room_count: 1, total_amount: '105.00' },
        rooms: [{
          booking_id: 42,
          booking_number: 'BK-42',
          room_number: '107',
          adults: 2,
          children: 0,
          extra_bed_count: 0,
          status: 'checked_in',
          payment_status: 'paid',
          balance_due: '0.00',
          total_amount: '105.00',
        }],
        remaining_balance: '0.00',
      });
    mocks.payBookingGroup
      .mockRejectedValueOnce(new APIError('Group remaining balance changed', 409))
      .mockResolvedValueOnce({ amount: '105.00' });

    const modal = renderModal(false, {
      group_number: 'GBK-LIVE',
      total_amount: 210,
      price_per_night: 210,
      balance_due: 210,
    });
    mocks.reloadPayments.mockImplementation(async () => {
      mocks.payments = [
        { id: 801, payment_status: 'completed', total_amount: 105, payment_method: 'Cash', payment_type: 'booking' },
      ];
      // Intentionally keep parent prop at stale 210 to verify liveBookingQuery drives checkout readiness.
      modal.rerenderModal({
        group_number: 'GBK-LIVE',
        total_amount: 210,
        price_per_night: 210,
        balance_due: 210,
      });
    });

    const dialog = await screen.findByRole('dialog');
    const firstSubmit = (await within(dialog).findByRole('button', {
      name: 'Record Group Payment (RM210.00)',
    })) as HTMLButtonElement;
    await waitFor(() => expect(firstSubmit.disabled).toBe(false));

    // Simulate external RM210->RM105 correction right before submit.
    liveTotal = 105;
    fireEvent.click(firstSubmit);

    expect(await within(dialog).findByText(/Group remaining balance changed/i)).toBeDefined();
    const updatedSubmit = (await within(dialog).findByRole('button', {
      name: 'Record Group Payment (RM105.00)',
    })) as HTMLButtonElement;
    await waitFor(() => expect(updatedSubmit.disabled).toBe(false));
    fireEvent.click(updatedSubmit);

    const proceed = within(dialog).getByRole('button', { name: 'Proceed to Checkout' }) as HTMLButtonElement;
    await waitFor(() => expect(proceed.disabled).toBe(false));
  });

  it('ignores a delayed payBookingGroup resolution after switching to another booking', async () => {
    let resolveDelayedPay!: (value: { amount: string }) => void;
    const delayedPayPromise = new Promise<{ amount: string }>((resolve) => {
      resolveDelayedPay = resolve;
    });
    const onConfirmCheckout = vi.fn().mockResolvedValue(undefined);
    mocks.payBookingGroup.mockReturnValueOnce(delayedPayPromise);
    mocks.fetchBookingGroup.mockResolvedValue({
      group: { id: 21, group_number: 'GBK-SWITCH', status: 'active', payment_status: 'unpaid', room_count: 2, total_amount: '200.00' },
      rooms: [
        { booking_id: 42, booking_number: 'BK-42', room_number: '107', adults: 2, children: 0, extra_bed_count: 0, status: 'checked_in', payment_status: 'unpaid', balance_due: '100.00', total_amount: '100.00' },
        { booking_id: 43, booking_number: 'BK-43', room_number: '108', adults: 2, children: 0, extra_bed_count: 0, status: 'checked_in', payment_status: 'unpaid', balance_due: '100.00', total_amount: '100.00' },
      ],
      remaining_balance: '200.00',
    });

    const modal = renderModal(false, {
      id: '42',
      group_number: 'GBK-SWITCH',
      payment_method: 'Cash',
    }, { onConfirmCheckout });
    const dialog = await screen.findByRole('dialog');

    const submitButton = (await within(dialog).findByRole('button', {
      name: 'Record Group Payment (RM200.00)',
    })) as HTMLButtonElement;
    await waitFor(() => expect(submitButton.disabled).toBe(false));
    fireEvent.click(submitButton);
    await waitFor(() => expect(mocks.payBookingGroup).toHaveBeenCalledTimes(1));

    // Switch modal to already-paid Booking 43 while Booking 42 payment is still in flight.
    mocks.payments = [
      { id: 901, payment_status: 'completed', total_amount: 100, payment_method: 'Bank Transfer', payment_type: 'booking' },
    ];
    modal.rerenderModal({
      id: '43',
      booking_number: 'BK-43',
      group_number: 'GBK-SWITCH',
      total_amount: 100,
      balance_due: 0,
      payment_status: 'paid',
      payment_method: 'Bank Transfer',
    });

    resolveDelayedPay({ amount: '200.00' });
    await Promise.resolve();
    await Promise.resolve();

    expect(mocks.reloadPayments).not.toHaveBeenCalled();
    const proceed = within(dialog).getByRole('button', { name: 'Proceed to Checkout' }) as HTMLButtonElement;
    await waitFor(() => expect(proceed.disabled).toBe(false));
    fireEvent.click(proceed);
    fireEvent.click(await within(dialog).findByRole('button', { name: 'Confirm Checkout' }));
    await waitFor(() => expect(onConfirmCheckout).toHaveBeenCalledWith(undefined, undefined));
  });

  it('shows retry alert and blocks payment and checkout when payment history fails to load', async () => {
    mocks.paymentsLoadError = true;
    mocks.fetchBookingGroup.mockResolvedValue({
      group: { id: 22, group_number: 'GBK-ERR', status: 'active', payment_status: 'unpaid', room_count: 1, total_amount: '100.00' },
      rooms: [{
        booking_id: 42,
        booking_number: 'BK-42',
        room_number: '107',
        adults: 2,
        children: 0,
        extra_bed_count: 0,
        status: 'checked_in',
        payment_status: 'unpaid',
        balance_due: '100.00',
        total_amount: '100.00',
      }],
      remaining_balance: '100.00',
    });

    renderModal(false, { group_number: 'GBK-ERR' });
    const dialog = await screen.findByRole('dialog');

    expect((await within(dialog).findAllByText(/Could not load payment history/i)).length).toBeGreaterThan(0);
    const submitButton = (await within(dialog).findByRole('button', {
      name: 'Record Group Payment (RM100.00)',
    })) as HTMLButtonElement;
    expect(submitButton.disabled).toBe(true);
    expect((within(dialog).getByRole('button', { name: 'Proceed to Checkout' }) as HTMLButtonElement).disabled).toBe(true);

    fireEvent.click(within(dialog).getByRole('button', { name: 'Try again' }));
    expect(mocks.reloadPayments).toHaveBeenCalledTimes(1);
  });

  it('does not overwrite an already-paid room tender when paying a sibling balance before checkout', async () => {
    mocks.payments = [
      { id: 701, payment_status: 'completed', total_amount: 100, payment_method: 'Cash', payment_type: 'booking' },
    ];
    mocks.payBookingGroup.mockResolvedValue({ amount: '120.00' });
    const onConfirmCheckout = vi.fn().mockResolvedValue(undefined);
    mocks.fetchBookingGroup
      .mockResolvedValueOnce({
        group: {
          id: 18,
          group_number: 'GBK-SIBLING',
          status: 'active',
          payment_status: 'partial',
          room_count: 2,
          total_amount: '220.00',
        },
        rooms: [
          {
            booking_id: 42,
            booking_number: 'BK-42',
            room_number: '107',
            adults: 2,
            children: 0,
            extra_bed_count: 0,
            status: 'checked_in',
            payment_status: 'paid',
            balance_due: '0.00',
            total_amount: '100.00',
          },
          {
            booking_id: 43,
            booking_number: 'BK-43',
            room_number: '108',
            adults: 2,
            children: 0,
            extra_bed_count: 0,
            status: 'checked_in',
            payment_status: 'unpaid',
            balance_due: '120.00',
            total_amount: '120.00',
          },
        ],
        remaining_balance: '120.00',
      })
      .mockResolvedValueOnce({
        group: {
          id: 18,
          group_number: 'GBK-SIBLING',
          status: 'active',
          payment_status: 'paid',
          room_count: 2,
          total_amount: '220.00',
        },
        rooms: [
          {
            booking_id: 42,
            booking_number: 'BK-42',
            room_number: '107',
            adults: 2,
            children: 0,
            extra_bed_count: 0,
            status: 'checked_in',
            payment_status: 'paid',
            balance_due: '0.00',
            total_amount: '100.00',
          },
          {
            booking_id: 43,
            booking_number: 'BK-43',
            room_number: '108',
            adults: 2,
            children: 0,
            extra_bed_count: 0,
            status: 'checked_in',
            payment_status: 'paid',
            balance_due: '0.00',
            total_amount: '120.00',
          },
        ],
        remaining_balance: '0.00',
      });

    renderModal(false, {
      group_number: 'GBK-SIBLING',
      total_amount: 100,
      balance_due: 0,
      payment_status: 'paid',
      payment_method: 'Bank Transfer',
    }, { onConfirmCheckout });
    const dialog = await screen.findByRole('dialog');

    const submitButton = (await within(dialog).findByRole('button', {
      name: 'Record Group Payment (RM120.00)',
    })) as HTMLButtonElement;
    await waitFor(() => expect(submitButton.disabled).toBe(false));
    fireEvent.click(submitButton);

    await waitFor(() => expect(mocks.payBookingGroup).toHaveBeenCalled());
    const proceed = within(dialog).getByRole('button', { name: 'Proceed to Checkout' }) as HTMLButtonElement;
    await waitFor(() => expect(proceed.disabled).toBe(false));
    fireEvent.click(proceed);
    fireEvent.click(await within(dialog).findByRole('button', { name: 'Confirm Checkout' }));
    await waitFor(() => expect(onConfirmCheckout).toHaveBeenCalledWith(undefined, undefined));
  });

  it('refreshes the displayed group balance after a stale-balance conflict', async () => {
    mocks.fetchBookingGroup
      .mockResolvedValueOnce({
        group: {
          id: 19,
          group_number: 'GBK-CONFLICT',
          status: 'active',
          payment_status: 'unpaid',
          room_count: 1,
          total_amount: '100.00',
        },
        rooms: [
          {
            booking_id: 42,
            booking_number: 'BK-42',
            room_number: '107',
            adults: 2,
            children: 0,
            extra_bed_count: 0,
            status: 'checked_in',
            payment_status: 'unpaid',
            balance_due: '100.00',
            total_amount: '100.00',
          },
        ],
        remaining_balance: '100.00',
      })
      .mockResolvedValueOnce({
        group: {
          id: 19,
          group_number: 'GBK-CONFLICT',
          status: 'active',
          payment_status: 'unpaid',
          room_count: 1,
          total_amount: '150.00',
        },
        rooms: [
          {
            booking_id: 42,
            booking_number: 'BK-42',
            room_number: '107',
            adults: 2,
            children: 0,
            extra_bed_count: 0,
            status: 'checked_in',
            payment_status: 'unpaid',
            balance_due: '150.00',
            total_amount: '150.00',
          },
        ],
        remaining_balance: '150.00',
      });
    mocks.payBookingGroup.mockRejectedValueOnce(new APIError('Group remaining balance changed', 409));

    renderModal(false, { group_number: 'GBK-CONFLICT' });
    const dialog = await screen.findByRole('dialog');
    const submitButton = (await within(dialog).findByRole('button', {
      name: 'Record Group Payment (RM100.00)',
    })) as HTMLButtonElement;
    await waitFor(() => expect(submitButton.disabled).toBe(false));
    fireEvent.click(submitButton);

    expect(await within(dialog).findByText(/Group remaining balance changed/i)).toBeDefined();
    expect(await within(dialog).findByRole('button', { name: 'Record Group Payment (RM150.00)' })).toBeDefined();
  });

  it('shows an error alert with Retry and disables group payment when the group fetch fails', async () => {
    mocks.fetchBookingGroup
      .mockRejectedValueOnce(new Error('Network down'))
      .mockResolvedValueOnce({
        group: {
          id: 13,
          group_number: 'GBK-RETRY',
          status: 'active',
          payment_status: 'unpaid',
          room_count: 1,
          total_amount: '100.00',
        },
        rooms: [
          {
            booking_id: 42,
            booking_number: 'BK-42',
            room_number: '107',
            adults: 2,
            children: 0,
            extra_bed_count: 0,
            status: 'checked_in',
            payment_status: 'unpaid',
            balance_due: '100.00',
            total_amount: '100.00',
          },
        ],
        remaining_balance: '100.00',
      });

    renderModal(false, { group_number: 'GBK-RETRY' });
    const dialog = await screen.findByRole('dialog');

    expect(await within(dialog).findByText(/Could not load group balance details/i)).toBeDefined();
    expect(within(dialog).queryByRole('button', { name: /Record Group Payment \(RM/i })).toBeNull();

    fireEvent.click(within(dialog).getByRole('button', { name: 'Try again' }));
    const submitButton = (await within(dialog).findByRole('button', {
      name: 'Record Group Payment (RM100.00)',
    })) as HTMLButtonElement;
    await waitFor(() => expect(submitButton.disabled).toBe(false));
  });

  it('hides group desk payment for company-billed grouped bookings', async () => {
    renderModal(false, { group_number: 'GBK-CO', company_id: 5, company_name: 'Acme Corp' });
    const dialog = await screen.findByRole('dialog');
    await waitFor(() => expect(mocks.fetchBookingGroup).not.toHaveBeenCalled());
    expect(within(dialog).queryByRole('button', { name: /Record Group Payment/i })).toBeNull();
    expect(within(dialog).queryByText(/recording payment here/i)).toBeNull();
  });

  it('blocks group payment while rates are being edited', async () => {
    mocks.hasPermission.mockImplementation((p: string) => p === 'payments:create' || p === 'bookings:update');
    mocks.fetchBookingGroup.mockResolvedValue({
      group: {
        id: 14,
        group_number: 'GBK-RATE',
        status: 'active',
        payment_status: 'unpaid',
        room_count: 1,
        total_amount: '210.00',
      },
      rooms: [
        {
          booking_id: 42,
          booking_number: 'BK-42',
          room_number: '107',
          adults: 2,
          children: 0,
          extra_bed_count: 0,
          status: 'checked_in',
          payment_status: 'unpaid',
          balance_due: '210.00',
          total_amount: '210.00',
        },
      ],
      remaining_balance: '210.00',
    });

    renderModal(false, { group_number: 'GBK-RATE', total_amount: 210, price_per_night: 210, balance_due: 210 });
    const dialog = await screen.findByRole('dialog');

    const submitButton = (await within(dialog).findByRole('button', {
      name: 'Record Group Payment (RM210.00)',
    })) as HTMLButtonElement;
    await waitFor(() => expect(submitButton.disabled).toBe(false));

    fireEvent.click(within(dialog).getByRole('button', { name: 'Edit Rates' }));
    expect(await within(dialog).findByText(/Save or cancel rate changes before recording payment/i)).toBeDefined();
    expect(submitButton.disabled).toBe(true);
  });

  it('cancels a slow pre-void group fetch so stale RM0 cannot overwrite post-void RM100', async () => {
    mocks.payments = [
      { id: 502, payment_status: 'completed', total_amount: 100, payment_method: 'Cash', payment_type: 'booking' },
    ];
    mocks.voidPayment.mockResolvedValue({ success: true });
    mocks.reloadPayments.mockImplementation(async () => {
      mocks.payments = mocks.payments.map((p) =>
        p.id === 502 ? { ...p, payment_status: 'void', void_reason: 'Correction' } : p,
      );
    });

    let resolveSlowInitial!: (value: unknown) => void;
    const slowInitialPromise = new Promise((resolve) => {
      resolveSlowInitial = resolve;
    });
    mocks.fetchBookingGroup
      .mockReturnValueOnce(slowInitialPromise)
      .mockResolvedValueOnce({
        group: {
          id: 15,
          group_number: 'GBK-RACE',
          status: 'active',
          payment_status: 'unpaid',
          room_count: 1,
          total_amount: '100.00',
        },
        rooms: [
          {
            booking_id: 42,
            booking_number: 'BK-42',
            room_number: '107',
            adults: 2,
            children: 0,
            extra_bed_count: 0,
            status: 'checked_in',
            payment_status: 'unpaid',
            balance_due: '100.00',
            total_amount: '100.00',
          },
        ],
        remaining_balance: '100.00',
      });

    renderModal(false, { group_number: 'GBK-RACE' });
    const dialog = await screen.findByRole('dialog');

    fireEvent.click(await within(dialog).findByRole('button', { name: 'Void payment' }));
    await submitReasonDialog('Void payment', 'Void payment', 'Correction');

    const submitButton = (await within(dialog).findByRole('button', {
      name: 'Record Group Payment (RM100.00)',
    })) as HTMLButtonElement;
    await waitFor(() => expect(submitButton.disabled).toBe(false));

    // Late resolution of the canceled pre-void fetch must not overwrite post-void RM100.
    resolveSlowInitial({
      group: { id: 15, group_number: 'GBK-RACE', status: 'active', payment_status: 'paid', room_count: 1, total_amount: '100.00' },
      rooms: [{ booking_id: 42, booking_number: 'BK-42', room_number: '107', adults: 2, children: 0, extra_bed_count: 0, status: 'checked_in', payment_status: 'paid', balance_due: '0.00', total_amount: '100.00' }],
      remaining_balance: '0.00',
    });
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect((within(dialog).getByRole('button', { name: 'Record Group Payment (RM100.00)' }) as HTMLButtonElement).disabled).toBe(false);
  });

  it('hides group payment controls when staff lacks payments:create', async () => {
    mocks.hasPermission.mockImplementation((p: string) => p === 'payments:delete');
    mocks.fetchBookingGroup.mockResolvedValue({
      group: {
        id: 16,
        group_number: 'GBK-RBAC',
        status: 'active',
        payment_status: 'unpaid',
        room_count: 1,
        total_amount: '100.00',
      },
      rooms: [
        {
          booking_id: 42,
          booking_number: 'BK-42',
          room_number: '107',
          adults: 2,
          children: 0,
          extra_bed_count: 0,
          status: 'checked_in',
          payment_status: 'unpaid',
          balance_due: '100.00',
          total_amount: '100.00',
        },
      ],
      remaining_balance: '100.00',
    });

    renderModal(false, { group_number: 'GBK-RBAC' });
    const dialog = await screen.findByRole('dialog');
    await waitFor(() => expect(mocks.fetchBookingGroup).toHaveBeenCalled());

    expect(within(dialog).queryByText(/recording payment here/i)).toBeNull();
    expect(within(dialog).queryByRole('button', { name: /Record Group Payment/i })).toBeNull();
  });

  it('re-locks the method picker to the OTA tender when the channel payout was voided', async () => {
    mocks.payments = [
      { id: 503, payment_status: 'void', payment_type: 'booking', total_amount: 100, payment_method: 'Agoda.com' },
    ];
    mocks.fetchBookingGroup.mockResolvedValue({
      group: {
        id: 17,
        group_number: 'GBK-OTA',
        status: 'active',
        payment_status: 'unpaid',
        room_count: 1,
        total_amount: '100.00',
      },
      rooms: [
        {
          booking_id: 42,
          booking_number: 'BK-42',
          room_number: '107',
          adults: 2,
          children: 0,
          extra_bed_count: 0,
          status: 'checked_in',
          payment_status: 'unpaid',
          balance_due: '100.00',
          channel_payout_recorded: false,
          total_amount: '100.00',
        },
      ],
      remaining_balance: '100.00',
    });

    renderModal(false, {
      group_number: 'GBK-OTA',
      source: 'online',
      booking_channel_name: 'Agoda',
      booking_channel_type: 'ota',
      booking_channel_settlement_methods: ['Agoda.com'],
      payment_method: 'Agoda.com',
      channel_payout_recorded: true,
    });
    const dialog = await screen.findByRole('dialog');

    await waitFor(() =>
      expect((within(dialog).getByTestId('room-payment-method') as HTMLInputElement).value).toBe('Agoda.com'),
    );
    const combobox = within(dialog).getByTestId('room-payment-method').parentElement!.querySelector('[role="combobox"]') as HTMLElement;
    expect(combobox.getAttribute('aria-disabled')).toBe('true');
  });

  it('hides the group payment banner and form in readOnly mode', async () => {
    mocks.fetchBookingGroup.mockResolvedValue({
      group: {
        id: 12,
        group_number: 'GBK-RO',
        status: 'active',
        payment_status: 'unpaid',
        room_count: 1,
        total_amount: '100.00',
      },
      rooms: [
        {
          booking_id: 42,
          booking_number: 'BK-42',
          room_number: '107',
          adults: 2,
          children: 0,
          extra_bed_count: 0,
          status: 'checked_in',
          payment_status: 'unpaid',
          balance_due: '100.00',
          total_amount: '100.00',
        },
      ],
      remaining_balance: '100.00',
    });

    renderModal(false, { group_number: 'GBK-RO' }, { readOnly: true });
    const dialog = await screen.findByRole('dialog');
    await waitFor(() => expect(mocks.fetchBookingGroup).toHaveBeenCalled());

    expect(within(dialog).queryByText(/recording payment here/i)).toBeNull();
    expect(within(dialog).queryByRole('button', { name: /Record Group Payment/i })).toBeNull();
  });
});

describe('CheckoutInvoiceModal payment idempotency', () => {
  it('reports no critical axe violations', async () => {
    renderModal();
    await screen.findByRole('dialog');
    await expectNoCriticalAxeViolations(document.body);
  });
    mocks.getVoidPreview.mockReset().mockResolvedValue(null);

  beforeEach(() => {
    mocks.recordPayment.mockReset();
    mocks.createLedgerPayment.mockReset();
    mocks.setPayments.mockReset();
    mocks.reloadPayments.mockReset().mockResolvedValue(undefined);
  });

  afterEach(() => {
    cleanup();
  });

  it('reuses a failed booking-payment key, rotates it after an edit, and clears it after success', async () => {
    // Fake timers with automatic advancement make RTL's waitFor polling
    // deterministic under parallel-suite load; the code under test has no
    // timers of its own (same pattern as the BookingDetailPage timezone test).
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const timeout = new Error('timeout');
      mocks.recordPayment
        .mockRejectedValueOnce(timeout)
        .mockRejectedValueOnce(timeout)
        .mockResolvedValueOnce({ id: 1 })
        .mockResolvedValueOnce({ id: 2 });
      renderModal();
      const dialog = await paymentDialog();

      fireEvent.click(within(dialog).getByRole('button', { name: 'Record Payment' }));
      await waitFor(() => expect(mocks.recordPayment).toHaveBeenCalledTimes(1));
      fireEvent.click(within(dialog).getByRole('button', { name: 'Record Payment' }));
      await waitFor(() => expect(mocks.recordPayment).toHaveBeenCalledTimes(2));
      const firstRequest = mocks.recordPayment.mock.calls[0][0];
      expect(mocks.recordPayment.mock.calls[1][0].idempotency_key).toBe(firstRequest.idempotency_key);

      fireEvent.mouseDown(within(dialog).getByRole('combobox'));
      fireEvent.click(await screen.findByRole('option', { name: 'Bank Transfer' }));
      fireEvent.click(within(dialog).getByRole('button', { name: 'Record Payment' }));
      await waitFor(() => expect(mocks.recordPayment).toHaveBeenCalledTimes(3));
      const changedRequest = mocks.recordPayment.mock.calls[2][0];
      expect(changedRequest.idempotency_key).not.toBe(firstRequest.idempotency_key);

      await waitFor(() => expect(within(dialog).getAllByRole('button', { name: 'Record Payment' })).toHaveLength(1));
      fireEvent.click(within(dialog).getByRole('button', { name: 'Record Payment' }));
      await waitFor(() => expect(within(dialog).getByRole('spinbutton')).toBeDefined());
      fireEvent.change(within(dialog).getByRole('spinbutton'), { target: { value: '100' } });
      fireEvent.click(within(dialog).getByRole('button', { name: 'Record Payment' }));
      await waitFor(() => expect(mocks.recordPayment).toHaveBeenCalledTimes(4));
      expect(mocks.recordPayment.mock.calls[3][0].idempotency_key).not.toBe(changedRequest.idempotency_key);
    } finally {
      vi.useRealTimers();
    }
  });

  it('reuses a failed ledger-payment key, rotates it after an edit, and clears it after success', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const timeout = new Error('timeout');
      mocks.createLedgerPayment
        .mockRejectedValueOnce(timeout)
        .mockRejectedValueOnce(timeout)
        .mockResolvedValueOnce({ id: 1 })
        .mockResolvedValueOnce({ id: 2 });
      renderModal(true);
      const dialog = await paymentDialog();

      fireEvent.click(within(dialog).getByRole('button', { name: 'Record Payment' }));
      await waitFor(() => expect(mocks.createLedgerPayment).toHaveBeenCalledTimes(1));
      const firstRequest = mocks.createLedgerPayment.mock.calls[0][1];

      fireEvent.change(within(dialog).getByLabelText('Reference (Optional)'), { target: { value: '   ' } });
      fireEvent.click(within(dialog).getByRole('button', { name: 'Record Payment' }));
      await waitFor(() => expect(mocks.createLedgerPayment).toHaveBeenCalledTimes(2));
      expect(mocks.createLedgerPayment.mock.calls[1][1].idempotency_key).toBe(firstRequest.idempotency_key);
      expect(mocks.createLedgerPayment.mock.calls[1][1].payment_reference).toBeUndefined();

      fireEvent.mouseDown(within(dialog).getByRole('combobox'));
      fireEvent.click(await screen.findByRole('option', { name: 'Bank Transfer' }));
      fireEvent.click(within(dialog).getByRole('button', { name: 'Record Payment' }));
      await waitFor(() => expect(mocks.createLedgerPayment).toHaveBeenCalledTimes(3));
      const changedRequest = mocks.createLedgerPayment.mock.calls[2][1];
      expect(changedRequest.idempotency_key).not.toBe(firstRequest.idempotency_key);

      await waitFor(() => expect(within(dialog).getAllByRole('button', { name: 'Record Payment' })).toHaveLength(1));
      fireEvent.click(within(dialog).getByRole('button', { name: 'Record Payment' }));
      await waitFor(() => expect(within(dialog).getByRole('spinbutton')).toBeDefined());
      fireEvent.change(within(dialog).getByRole('spinbutton'), { target: { value: '100' } });
      fireEvent.click(within(dialog).getByRole('button', { name: 'Record Payment' }));
      await waitFor(() => expect(mocks.createLedgerPayment).toHaveBeenCalledTimes(4));
      expect(mocks.createLedgerPayment.mock.calls[3][1].idempotency_key).not.toBe(changedRequest.idempotency_key);
    } finally {
      vi.useRealTimers();
    }
  });

  // Review finding I2. This test used to assert the OPPOSITE -- that the key was
  // cleared as soon as the POST resolved. That is the double-charge path: the
  // payment COMMITS, the refresh then throws, the catch reports "Failed to record
  // payment" for money that is already recorded, and because the key was already
  // released the staff retry mints a NEW one and charges the guest a second time.
  // The attempt is now released only after every step that can throw, so an
  // identical retry replays server-side under the same key.
  it('retains a committed ledger-payment key when the refresh afterwards fails', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const refreshFailure = new Error('refresh failed');
      const consoleError = vi.spyOn(console, 'error').mockImplementation(() => undefined);
      mocks.createLedgerPayment
        .mockResolvedValueOnce({ id: 1 })
        .mockResolvedValueOnce({ id: 2 });
      mocks.reloadPayments
        .mockRejectedValueOnce(refreshFailure)
        .mockResolvedValueOnce(undefined);
      renderModal(true);
      const dialog = await paymentDialog();

      fireEvent.click(within(dialog).getByRole('button', { name: 'Record Payment' }));
      await waitFor(() => expect(mocks.createLedgerPayment).toHaveBeenCalledTimes(1));
      fireEvent.click(within(dialog).getByRole('button', { name: 'Record Payment' }));
      await waitFor(() => expect(mocks.createLedgerPayment).toHaveBeenCalledTimes(2));

      expect(mocks.createLedgerPayment.mock.calls[1][1].idempotency_key)
        .toBe(mocks.createLedgerPayment.mock.calls[0][1].idempotency_key);
      consoleError.mockRestore();
    } finally {
      vi.useRealTimers();
    }
  });
});

// Pre-integrity-rework bookings carry the deposit only in booking columns with
// no `payment_type='deposit'` row, so refund_deposit's ledger-only ceiling sees
// nothing held and always refuses. `useDepositResolution` repairs that lazily
// at refund time: it asserts the collected amount through the booking update
// (the server mints the missing deposit payment under the booking lock), then
// refunds against the now-real ledger row.
describe('CheckoutInvoiceModal legacy deposit handling', () => {
  beforeEach(() => {
    mocks.updateBooking.mockReset().mockResolvedValue({});
    mocks.refundDeposit.mockReset().mockResolvedValue({ id: 9, payment_status: 'refunded' });
    mocks.voidPayment.mockReset().mockResolvedValue({});
    mocks.revertDepositRefund.mockReset().mockResolvedValue({});
    mocks.revertDepositVoid.mockReset().mockResolvedValue({});
    mocks.setPayments.mockReset();
    mocks.setDepositRefunded.mockReset();
    mocks.hasPermission.mockReset().mockReturnValue(true);
    mocks.reloadPayments.mockReset().mockResolvedValue(undefined);
    mocks.payments = [];
  });

  afterEach(() => {
    cleanup();
  });

  it('records the collected deposit via updateBooking before refunding a flag-only deposit', async () => {
    renderModal(false, { deposit_paid: true, deposit_amount: 50 });
    const dialog = await screen.findByRole('dialog');

    selectResolutionOption(dialog, /Refund deposit/i);
    fillRefundNote(dialog);
    fireEvent.click(await within(dialog).findByRole('button', { name: 'Refund RM50.00' }));

    await waitFor(() =>
      expect(mocks.refundDeposit).toHaveBeenCalledWith('42', 'Cash', 50, {
        transaction_reference: undefined,
        note: 'returned at checkout',
      }),
    );
    expect(mocks.updateBooking).toHaveBeenCalledWith('42', {
      deposit_paid: true,
      deposit_amount: 50,
    });
    // The collection assertion must land before the refund call so the
    // minted deposit row exists when the ceiling is evaluated.
    expect(mocks.updateBooking.mock.invocationCallOrder[0])
      .toBeLessThan(mocks.refundDeposit.mock.invocationCallOrder[0]);
    expect(mocks.reloadPayments).toHaveBeenCalled();
  });

  it('mints the shortfall first when the recorded deposit under-covers the mirror', async () => {
    // One deposit row exists but the booking mirror asserts more — the
    // backend gate reads max(collected, mirror), so the refund must draw on
    // the full asserted amount. The hook tops the ledger up via the booking
    // update before refunding.
    mocks.payments = [
      { id: 1, payment_status: 'completed', payment_type: 'deposit', total_amount: 30 },
    ];
    renderModal(false, { deposit_paid: true, deposit_amount: 50 });
    const dialog = await screen.findByRole('dialog');

    selectResolutionOption(dialog, /Refund deposit/i);
    fillRefundNote(dialog);
    // The CTA already shows the post-mint amount the refund will draw.
    fireEvent.click(await within(dialog).findByRole('button', { name: 'Refund RM50.00' }));

    await waitFor(() =>
      expect(mocks.refundDeposit).toHaveBeenCalledWith('42', 'Cash', 50, {
        transaction_reference: undefined,
        note: 'returned at checkout',
      }),
    );
    expect(mocks.updateBooking).toHaveBeenCalledWith('42', {
      deposit_paid: true,
      deposit_amount: 50,
    });
    expect(mocks.updateBooking.mock.invocationCallOrder[0])
      .toBeLessThan(mocks.refundDeposit.mock.invocationCallOrder[0]);
  });

  it('does not assert a collection when a deposit payment already covers the refund', async () => {
    mocks.payments = [
      { id: 1, payment_status: 'completed', payment_type: 'deposit', total_amount: 50 },
    ];
    renderModal(false, { deposit_paid: true, deposit_amount: 50 });
    const dialog = await screen.findByRole('dialog');

    selectResolutionOption(dialog, /Refund deposit/i);
    fillRefundNote(dialog);
    fireEvent.click(await within(dialog).findByRole('button', { name: 'Refund RM50.00' }));

    await waitFor(() =>
      expect(mocks.refundDeposit).toHaveBeenCalledWith('42', 'Cash', 50, {
        transaction_reference: undefined,
        note: 'returned at checkout',
      }),
    );
    expect(mocks.updateBooking).not.toHaveBeenCalled();
  });

  it('persists a deposit waive through updateBooking and unblocks checkout', async () => {
    // A completed booking payment zeroes the balance so the deposit gate is
    // the only thing holding "Proceed to Checkout" disabled. With no deposit
    // rows, "Cancel uncollected deposit" auto-routes to the mirror waive.
    mocks.payments = [
      { id: 2, payment_status: 'completed', payment_type: 'booking', total_amount: 100 },
    ];
    renderModal(false, { deposit_paid: true, deposit_amount: 50 });
    const dialog = await screen.findByRole('dialog');

    const proceed = within(dialog).getByRole('button', { name: 'Proceed to Checkout' });
    expect((proceed as HTMLButtonElement).disabled).toBe(true);

    selectResolutionOption(dialog, /Cancel uncollected deposit/i);
    fireEvent.change(within(dialog).getByLabelText(/^Reason/), { target: { value: 'Lost keycard' } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel deposit record' }));
    // The destructive confirm stays in the modal, after the section's reason.
    const confirmDialog = await screen.findByRole('dialog', { name: 'Cancel deposit' });
    fireEvent.click(within(confirmDialog).getByRole('button', { name: 'Cancel deposit' }));

    await waitFor(() =>
      expect(mocks.updateBooking).toHaveBeenCalledWith('42', {
        deposit_paid: false,
        deposit_amount: 0,
        payment_note: 'Deposit waived: Lost keycard',
      }),
    );
    expect(mocks.voidPayment).not.toHaveBeenCalled();
    await waitFor(() =>
      expect((within(dialog).getByRole('button', { name: 'Proceed to Checkout' }) as HTMLButtonElement).disabled).toBe(false),
    );
  });

  it('keeps checkout locked and surfaces the error when the server rejects the waive', async () => {
    mocks.payments = [
      { id: 2, payment_status: 'completed', payment_type: 'booking', total_amount: 100 },
    ];
    mocks.updateBooking.mockRejectedValue(new Error('Server rejected the deposit waive'));
    renderModal(false, { deposit_paid: true, deposit_amount: 50 });
    const dialog = await screen.findByRole('dialog');

    selectResolutionOption(dialog, /Cancel uncollected deposit/i);
    fireEvent.change(within(dialog).getByLabelText(/^Reason/), { target: { value: 'Lost keycard' } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel deposit record' }));
    const confirmDialog = await screen.findByRole('dialog', { name: 'Cancel deposit' });
    fireEvent.click(within(confirmDialog).getByRole('button', { name: 'Cancel deposit' }));

    await waitFor(() =>
      expect(within(dialog).getByText(/Server rejected the deposit waive/i)).toBeDefined(),
    );
    expect(
      (within(dialog).getByRole('button', { name: 'Proceed to Checkout' }) as HTMLButtonElement).disabled,
    ).toBe(true);
  });
});

// The incident this guards against: a held deposit was summed into the
// folio's "paid" total, so a fully-paid bill plus a deposit read as
// "Overpayment" — and the deposit row carried a working delete button, which
// is how the refund obligation was voided. Deposit-type rows are now excluded
// from the balance math and render in their own group with no edit/delete
// affordances; the resolution card resolves the deposit through guided
// refund/forfeit/cancel options.
describe('CheckoutInvoiceModal deposit display + forfeit', () => {
  const depositRow = { id: 1, payment_status: 'completed', payment_type: 'deposit', total_amount: 50, payment_method: 'cash' };
  const billPayment = { id: 2, payment_status: 'completed', payment_type: 'booking', total_amount: 100, payment_method: 'cash' };

  beforeEach(() => {
    mocks.forfeitDeposit.mockReset().mockResolvedValue({ id: 3, payment_status: 'completed', payment_type: 'deposit_forfeited', total_amount: 50 });
    mocks.updatePayment.mockReset().mockResolvedValue({ ...depositRow, payment_method: 'bank_transfer' });
    mocks.voidPayment.mockReset().mockResolvedValue({});
    mocks.revertDepositRefund.mockReset().mockResolvedValue({});
    mocks.revertDepositVoid.mockReset().mockResolvedValue({});
    mocks.updateBooking.mockReset().mockResolvedValue({});
    mocks.reloadPayments.mockReset().mockResolvedValue(undefined);
    mocks.setPayments.mockReset();
    mocks.hasPermission.mockReset().mockReturnValue(true);
    mocks.payments = [depositRow, billPayment];
  });

  afterEach(() => {
    cleanup();
  });

  it('shows the bill balance as Paid — not Overpayment — when the bill is settled and a deposit is held', async () => {
    renderModal(false, { deposit_paid: true, deposit_amount: 50 });
    const dialog = await screen.findByRole('dialog');

    await waitFor(() => expect(within(dialog).getByText('Bill balance: RM0.00 — Paid')).toBeDefined());
    expect(within(dialog).queryByText('Overpayment')).toBeNull();
    // The held deposit renders labeled, outside the bill-payments rows…
    expect(within(dialog).getByText('Deposit held')).toBeDefined();
    // …and carries no void control — the only void button in the folio
    // belongs to the real bill payment.
    expect(within(dialog).getAllByTestId('BlockIcon')).toHaveLength(1);
    expect(within(dialog).queryByTestId('DeleteIcon')).toBeNull();
    // An unresolved deposit still holds the checkout gate — the readiness
    // strip names the blocker.
    expect(
      within(dialog).getByText('Checkout is not ready — Resolve the RM50.00 security deposit'),
    ).toBeDefined();
    expect(
      (within(dialog).getByRole('button', { name: 'Proceed to Checkout' }) as HTMLButtonElement).disabled,
    ).toBe(true);
  });

  it('keeps the real outstanding balance collectible when only part of the bill is paid', async () => {
    mocks.payments = [depositRow, { ...billPayment, total_amount: 40 }];
    renderModal(false, { deposit_paid: true, deposit_amount: 50 });
    const dialog = await screen.findByRole('dialog');

    await waitFor(() => expect(within(dialog).getByText('Bill balance: RM60.00 — Partially Paid')).toBeDefined());
    expect(within(dialog).getAllByRole('button', { name: 'Record Payment' }).length).toBeGreaterThan(0);
  });

  it('lists every unmet condition in the readiness strip when the bill and deposit are both unresolved', async () => {
    mocks.payments = [];
    renderModal(false, { deposit_paid: true, deposit_amount: 50 });
    const dialog = await screen.findByRole('dialog');

    await waitFor(() =>
      expect(
        within(dialog).getByText(
          'Checkout is not ready — Resolve the RM50.00 security deposit · Settle the outstanding bill balance of RM100.00',
        ),
      ).toBeDefined(),
    );
    expect(within(dialog).getByText('Bill balance: RM100.00 — Outstanding')).toBeDefined();
    expect(
      (within(dialog).getByRole('button', { name: 'Proceed to Checkout' }) as HTMLButtonElement).disabled,
    ).toBe(true);
  });

  it('shows the ready strip and releases the gate once the deposit is resolved and the bill is paid', async () => {
    mocks.payments = [
      depositRow,
      { id: 4, payment_status: 'refunded', payment_type: 'refund', total_amount: 50, payment_method: 'Cash' },
      billPayment,
    ];
    renderModal(false, { deposit_paid: true, deposit_amount: 50 });
    const dialog = await screen.findByRole('dialog');

    await waitFor(() =>
      expect(
        within(dialog).getByText('Ready for checkout — Bill paid · Deposit refunded RM50.00 via Cash'),
      ).toBeDefined(),
    );
    expect(
      (within(dialog).getByRole('button', { name: 'Proceed to Checkout' }) as HTMLButtonElement).disabled,
    ).toBe(false);
  });

  it('still shows "No payments recorded yet" when the only rows are voided', async () => {
    // `payments` now retains void rows — the empty state must key off the
    // displayed (completed + refunded) groups, not the raw array.
    mocks.payments = [{ ...depositRow, payment_status: 'void' }];
    renderModal(false, { deposit_paid: false });
    const dialog = await screen.findByRole('dialog');

    await waitFor(() => expect(within(dialog).getByText('No payments recorded yet')).toBeDefined());
  });

  it('forfeits the deposit through the service and releases the checkout gate on a full forfeit', async () => {
    // reloadPayments mirrors the server truth: after the forfeit, a
    // deposit_forfeited row covers the held amount and the gate opens.
    mocks.reloadPayments.mockImplementation(async () => {
      mocks.payments = [
        ...mocks.payments,
        { id: 3, payment_status: 'completed', payment_type: 'deposit_forfeited', total_amount: 50, payment_method: 'cash' },
      ];
    });
    renderModal(false, { deposit_paid: true, deposit_amount: 50 });
    const dialog = await screen.findByRole('dialog');

    const proceed = within(dialog).getByRole('button', { name: 'Proceed to Checkout' }) as HTMLButtonElement;
    expect(proceed.disabled).toBe(true);

    selectResolutionOption(dialog, /Forfeit deposit/i);
    await selectComboboxOption(
      within(dialog).getByRole('combobox', { name: /forfeit reason/i }),
      'Room damage',
    );
    fireEvent.click(within(dialog).getByRole('button', { name: 'Review forfeiture' }));
    // The review step is the forfeit confirm — it states the retain/refund
    // split before the destructive submit.
    expect(
      within(dialog).getByText('You are retaining RM50.00 of the deposit — RM0.00 will remain to refund.'),
    ).toBeDefined();
    fireEvent.click(await within(dialog).findByRole('button', { name: 'Forfeit RM50.00' }));

    await waitFor(() => expect(mocks.forfeitDeposit).toHaveBeenCalledWith('42', 50, 'Room damage', undefined));
    await waitFor(() =>
      expect(
        (within(dialog).getByRole('button', { name: 'Proceed to Checkout' }) as HTMLButtonElement).disabled,
      ).toBe(false),
    );
    expect(mocks.reloadPayments).toHaveBeenCalled();
  });

  it('keeps the checkout gate locked after a partial forfeit', async () => {
    mocks.reloadPayments.mockImplementation(async () => {
      mocks.payments = [
        ...mocks.payments,
        { id: 3, payment_status: 'completed', payment_type: 'deposit_forfeited', total_amount: 20, payment_method: 'cash' },
      ];
    });
    renderModal(false, { deposit_paid: true, deposit_amount: 50 });
    const dialog = await screen.findByRole('dialog');

    selectResolutionOption(dialog, /Forfeit deposit/i);
    fireEvent.change(within(dialog).getByLabelText('Forfeit amount'), { target: { value: '20' } });
    await selectComboboxOption(
      within(dialog).getByRole('combobox', { name: /forfeit reason/i }),
      'Room damage',
    );
    fireEvent.click(within(dialog).getByRole('button', { name: 'Review forfeiture' }));
    fireEvent.click(await within(dialog).findByRole('button', { name: 'Forfeit RM20.00' }));

    await waitFor(() => expect(mocks.forfeitDeposit).toHaveBeenCalledWith('42', 20, 'Room damage', undefined));
    // RM30 of the deposit is still held, so checkout stays blocked — the
    // readiness strip names the new remainder.
    await waitFor(() =>
      expect(
        within(dialog).getByText(/Checkout is not ready — Resolve the RM30\.00 security deposit/),
      ).toBeDefined(),
    );
    expect(
      (within(dialog).getByRole('button', { name: 'Proceed to Checkout' }) as HTMLButtonElement).disabled,
    ).toBe(true);
  });

  it('releases the checkout gate when forfeit rows on the ledger already cover the held deposit', async () => {
    // The deposit is resolved by the ledger itself — no click this session.
    // The status is derived from the rows so an out-of-band un-forfeit (void
    // of the deposit_forfeited row) would re-arm the gate on the next reload.
    mocks.payments = [
      depositRow,
      { id: 3, payment_status: 'completed', payment_type: 'deposit_forfeited', total_amount: 50, payment_method: 'cash' },
      billPayment,
    ];
    renderModal(false, { deposit_paid: true, deposit_amount: 50 });
    const dialog = await screen.findByRole('dialog');

    // The folio chip and the resolution strip both read forfeited.
    expect(within(dialog).getAllByText('Deposit forfeited').length).toBeGreaterThan(0);
    await waitFor(() =>
      expect(
        (within(dialog).getByRole('button', { name: 'Proceed to Checkout' }) as HTMLButtonElement).disabled,
      ).toBe(false),
    );
    expect(mocks.forfeitDeposit).not.toHaveBeenCalled();
  });

  it('keeps the checkout gate locked when a partial forfeit row leaves money held', async () => {
    mocks.payments = [
      depositRow,
      { id: 3, payment_status: 'completed', payment_type: 'deposit_forfeited', total_amount: 20, payment_method: 'cash' },
      billPayment,
    ];
    renderModal(false, { deposit_paid: true, deposit_amount: 50 });
    const dialog = await screen.findByRole('dialog');

    await waitFor(() => expect(within(dialog).getAllByText('Deposit forfeited').length).toBeGreaterThan(0));
    // RM30 of the deposit is still refundable, so checkout stays blocked.
    expect(
      (within(dialog).getByRole('button', { name: 'Proceed to Checkout' }) as HTMLButtonElement).disabled,
    ).toBe(true);
    // …and the forfeit field defaults to the remaining refundable amount.
    selectResolutionOption(dialog, /Forfeit deposit/i);
    expect(
      ((await within(dialog).findByLabelText('Forfeit amount')) as HTMLInputElement).value,
    ).toBe('30.00');
  });

  it('flags an over-ceiling forfeit amount and keeps the action disabled', async () => {
    renderModal(false, { deposit_paid: true, deposit_amount: 50 });
    const dialog = await screen.findByRole('dialog');

    selectResolutionOption(dialog, /Forfeit deposit/i);
    fireEvent.change(within(dialog).getByLabelText('Forfeit amount'), { target: { value: '60' } });
    await selectComboboxOption(
      within(dialog).getByRole('combobox', { name: /forfeit reason/i }),
      'Room damage',
    );

    await waitFor(() =>
      expect(within(dialog).getByText(/Cannot exceed RM50\.00/)).toBeDefined(),
    );
    // With a valid reason picked, the over-ceiling amount is the only thing
    // holding the review step back.
    expect(
      (within(dialog).getByRole('button', { name: 'Review forfeiture' }) as HTMLButtonElement).disabled,
    ).toBe(true);
    expect(mocks.forfeitDeposit).not.toHaveBeenCalled();
  });

  // A wrong tender on a posted deposit row can't be voided (in-house deposit
  // voids are guarded), so the row exposes a method-only correction: Edit
  // opens a form with just the tender Select, and the PATCH sends only
  // payment_method — amount/date/reference would 400 on a completed row.
  it('lets staff correct a deposit row method — method-only form', async () => {
    renderModal(false, { deposit_paid: true, deposit_amount: 50 });
    const dialog = await screen.findByRole('dialog');

    await waitFor(() => expect(within(dialog).getByText('Deposit held')).toBeDefined());
    // Scope to the deposits section — the section header sits in its own Box
    // directly above the rows, so two levels up is the section container.
    const depositsHeader = within(dialog).getByText(/Deposits — collateral/i);
    const depositSection = depositsHeader.parentElement!.parentElement!;
    // The deposit row gets Edit but never Void — the folio's only void
    // button still belongs to the bill payment.
    expect(within(depositSection).queryByTestId('BlockIcon')).toBeNull();
    expect(within(dialog).getAllByTestId('BlockIcon')).toHaveLength(1);

    fireEvent.click(
      within(depositSection).getByRole('button', { name: 'Edit deposit payment method' }),
    );

    // Method-only form: the tender Select renders; amount, date, reference
    // and notes fields do not — the backend keeps them immutable.
    await within(depositSection).findByRole('combobox');
    expect(within(depositSection).queryByLabelText('Amount')).toBeNull();
    expect(within(depositSection).queryByLabelText('Payment Date')).toBeNull();
    expect(within(depositSection).queryByLabelText('Reference')).toBeNull();
    expect(within(depositSection).queryByLabelText('Notes')).toBeNull();

    fireEvent.mouseDown(within(depositSection).getByRole('combobox'));
    fireEvent.click(await screen.findByRole('option', { name: 'Bank Transfer' }));
    fireEvent.click(within(depositSection).getByRole('button', { name: 'Save' }));

    await waitFor(() => expect(mocks.updatePayment).toHaveBeenCalledTimes(1));
    expect(mocks.updatePayment).toHaveBeenCalledWith(1, { payment_method: 'Bank Transfer' });
    // No amount/payment_date/transaction_reference keys — sending them on a
    // posted deposit row would be rejected server-side.
    expect(Object.keys(mocks.updatePayment.mock.calls[0][1])).toEqual(['payment_method']);
  });

  // The desk keyed RM145 for a collection that was actually RM105. The pencil
  // edits the amount in place; method and date stay locked, and Save stays
  // disabled until the reason is long enough to audit.
  it('lets staff correct a posted bill payment from RM145 to RM105 with a reason', async () => {
    mocks.payments = [{
      id: 8,
      payment_status: 'completed',
      payment_type: 'booking',
      total_amount: 145,
      payment_method: 'Cash',
      notes: 'EXTEND 4/12',
      payment_date: '2026-12-04T04:00:00.000Z',
    }];
    mocks.updatePayment.mockReset().mockResolvedValue({
      id: 8,
      payment_status: 'completed',
      payment_type: 'booking',
      total_amount: 105,
      payment_method: 'Cash',
      notes: 'EXTEND 4/12',
    });
    renderModal(false, { deposit_paid: false, total_amount: 500 });
    const dialog = await screen.findByRole('dialog');

    fireEvent.click(await within(dialog).findByRole('button', { name: 'Edit payment' }));
    const amount = (await within(dialog).findAllByLabelText('Amount') as HTMLInputElement[])
      .find((input) => input.value === '145');
    expect(amount).toBeTruthy();
    expect(within(dialog).queryByLabelText('Reason for amount change')).toBeNull();
    // Method is editable on posted bill payments (with a reason); payment date stays locked.
    expect(
      within(dialog).getAllByRole('combobox').every((el) => el.getAttribute('aria-disabled') !== 'true'),
    ).toBe(true);
    expect(
      (within(dialog).getAllByLabelText('Payment Date') as HTMLInputElement[]).some((input) => input.disabled),
    ).toBe(true);

    fireEvent.change(amount!, { target: { value: '105' } });
    const save = within(dialog).getByRole('button', { name: 'Save' }) as HTMLButtonElement;
    expect(save.disabled).toBe(true);
    const reason = within(dialog).getByLabelText(/Reason for amount change/);
    fireEvent.change(reason, { target: { value: 'ok' } });
    expect(save.disabled).toBe(true);
    fireEvent.change(reason, { target: { value: '  keyed 145, collected 105  ' } });
    expect(save.disabled).toBe(false);
    fireEvent.click(save);

    await waitFor(() => expect(mocks.updatePayment).toHaveBeenCalledTimes(1));
    expect(mocks.updatePayment).toHaveBeenCalledWith(8, {
      amount: 105,
      notes: 'EXTEND 4/12',
      amount_change_reason: 'keyed 145, collected 105',
    });
    expect(Object.keys(mocks.updatePayment.mock.calls[0][1])).toEqual([
      'amount',
      'notes',
      'amount_change_reason',
    ]);
  });

  it('lets staff correct a posted bill payment method from Cash to Bank Transfer with a reason', async () => {
    mocks.hasPermission.mockImplementation((p: string) => p === 'payments:update');
    mocks.payments = [{
      id: 9,
      payment_status: 'completed',
      payment_type: 'booking',
      total_amount: 105,
      payment_method: 'Cash',
      notes: 'Front desk collection',
      payment_date: '2026-12-29T04:00:00.000Z',
    }];
    mocks.updatePayment.mockReset().mockResolvedValue({
      id: 9,
      payment_status: 'completed',
      payment_type: 'booking',
      total_amount: 105,
      payment_method: 'Bank Transfer',
      notes: 'Front desk collection',
    });
    renderModal(false, { deposit_paid: false, total_amount: 500 });
    const dialog = await screen.findByRole('dialog');

    fireEvent.click(await within(dialog).findByRole('button', { name: 'Edit payment' }));
    expect(within(dialog).queryByLabelText(/Reason for payment method change/)).toBeNull();

    const methodCombobox = within(dialog).getAllByRole('combobox').find((el) => el.textContent?.includes('Cash'));
    expect(methodCombobox).toBeTruthy();
    await selectComboboxOption(methodCombobox!, 'Bank Transfer');

    const save = within(dialog).getByRole('button', { name: 'Save' }) as HTMLButtonElement;
    expect(save.disabled).toBe(true);

    const reason = within(dialog).getByLabelText(/Reason for payment method change/);
    fireEvent.change(reason, { target: { value: 'no' } });
    expect(save.disabled).toBe(true);
    fireEvent.change(reason, { target: { value: '  Guest paid via MAE QR, keyed as Cash  ' } });
    expect(save.disabled).toBe(false);
    fireEvent.click(save);

    await waitFor(() => expect(mocks.updatePayment).toHaveBeenCalledTimes(1));
    expect(mocks.updatePayment).toHaveBeenCalledWith(9, {
      amount: 105,
      payment_method: 'Bank Transfer',
      notes: 'Front desk collection',
      method_change_reason: 'Guest paid via MAE QR, keyed as Cash',
    });
  });

  it('routes Cancel uncollected deposit through voidPayment (with the reason) for each held deposit row', async () => {
    mocks.hasPermission.mockImplementation((p: string) => p === 'payments:delete');
    // After the void, the rows come back voided → the card flips to the
    // cancelled strip and the checkout gate releases.
    mocks.reloadPayments.mockImplementation(async () => {
      mocks.payments = mocks.payments.map((p) =>
        p.id === depositRow.id ? { ...p, payment_status: 'void' } : p,
      );
    });
    // The backend drops the booking mirror when the last deposit row voids;
    // the test's booking prop can't change mid-flight, so it starts clear.
    renderModal(false, { deposit_paid: false });
    const dialog = await screen.findByRole('dialog');

    selectResolutionOption(dialog, /Cancel uncollected deposit/i);
    // The cancel panel requires a reason and warns it is not a refund.
    expect(within(dialog).getByText('This does not issue a refund.')).toBeDefined();
    fireEvent.change(within(dialog).getByLabelText(/^Reason/), {
      target: { value: 'Recorded but never collected' },
    });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cancel deposit record' }));
    // The destructive confirm stays in the modal — title and confirm button
    // are both 'Cancel deposit'.
    const confirmDialog = await screen.findByRole('dialog', { name: 'Cancel deposit' });
    fireEvent.click(within(confirmDialog).getByRole('button', { name: 'Cancel deposit' }));

    await waitFor(() =>
      expect(mocks.voidPayment).toHaveBeenCalledWith(depositRow.id, 'Recorded but never collected'),
    );
    expect(mocks.updateBooking).not.toHaveBeenCalled();
    expect(mocks.reloadPayments).toHaveBeenCalled();
    await waitFor(() =>
      expect(within(dialog).getByText('Cancelled — not collected')).toBeDefined(),
    );
    await waitFor(() =>
      expect(
        (within(dialog).getByRole('button', { name: 'Proceed to Checkout' }) as HTMLButtonElement).disabled,
      ).toBe(false),
    );
  });

  it('disables the cancel option without payments:delete when deposit rows exist', async () => {
    mocks.hasPermission.mockReturnValue(false);
    renderModal(false, { deposit_paid: true, deposit_amount: 50 });
    const dialog = await screen.findByRole('dialog');

    // Row-backed deposit → the cancel route needs payments:delete. The
    // option renders aria-disabled with a caption rather than hiding.
    const cancelOption = within(dialog).getByRole('radio', { name: /Cancel uncollected deposit/i });
    expect(cancelOption.getAttribute('aria-disabled')).toBe('true');
    expect(
      within(dialog).getByText('Requires the payments:delete permission'),
    ).toBeDefined();

    fireEvent.click(cancelOption);
    expect(within(dialog).queryByRole('button', { name: 'Cancel deposit record' })).toBeNull();
  });

  it('shows Restore deposit when a voided deposit row exists and calls revertDepositVoid', async () => {
    mocks.hasPermission.mockImplementation((p: string) => p === 'payments:delete');
    mocks.revertDepositVoid.mockReset().mockResolvedValue({ deposit_restored: true });
    mocks.reloadPayments.mockReset().mockResolvedValue(undefined);
    mocks.payments = [{ ...depositRow, payment_status: 'void' }];
    renderModal(false, { deposit_paid: false });
    const dialog = await screen.findByRole('dialog');

    fireEvent.click(within(dialog).getByRole('button', { name: /^Restore deposit$/ }));
    expect(mocks.revertDepositVoid).not.toHaveBeenCalled();
    await submitReasonDialog('Restore deposit', 'Restore deposit', 'Guest did pay the deposit');
    await waitFor(() =>
      expect(mocks.revertDepositVoid).toHaveBeenCalledWith('42', 'Guest did pay the deposit'),
    );
    expect(mocks.reloadPayments).toHaveBeenCalled();
  });

  it('does not offer the refund revert to the front desk (no payments:manage)', async () => {
    const receptionist = new Set([
      'payments:create', 'payments:read', 'payments:update', 'payments:refund', 'payments:delete',
    ]);
    mocks.hasPermission.mockImplementation((p: string) => receptionist.has(p));
    mocks.payments = [
      depositRow,
      { id: 4, payment_status: 'refunded', payment_type: 'refund', total_amount: 50, payment_method: 'Cash' },
      billPayment,
    ];
    renderModal(false, { deposit_paid: true, deposit_amount: 50 });
    const dialog = await screen.findByRole('dialog');

    await within(dialog).findByText('Deposit refunded');
    const revert = within(dialog).queryByRole('button', { name: 'Revert refund' }) as HTMLButtonElement | null;
    expect(revert === null || revert.disabled).toBe(true);
    // …while the posted bill payment is still voidable.
    expect(within(dialog).getAllByRole('button', { name: 'Void payment' })).toHaveLength(1);
  });

  it('reverts a deposit refund through the reason dialog under payments:manage', async () => {
    mocks.hasPermission.mockImplementation((p: string) => p === 'payments:manage');
    // After the revert the refund row reads void → the deposit re-opens.
    mocks.reloadPayments.mockImplementation(async () => {
      mocks.payments = mocks.payments.map((p) =>
        p.payment_type === 'refund' ? { ...p, payment_status: 'void' } : p,
      );
    });
    mocks.payments = [
      depositRow,
      { id: 4, payment_status: 'refunded', payment_type: 'refund', total_amount: 50, payment_method: 'Cash' },
      billPayment,
    ];
    renderModal(false, { deposit_paid: true, deposit_amount: 50 });
    const dialog = await screen.findByRole('dialog');

    fireEvent.click(await within(dialog).findByRole('button', { name: 'Revert refund' }));
    await submitReasonDialog('Revert deposit refund', 'Revert refund', 'Refund keyed on the wrong booking');

    await waitFor(() =>
      expect(mocks.revertDepositRefund).toHaveBeenCalledWith('42', 'Refund keyed on the wrong booking'),
    );
    expect(mocks.reloadPayments).toHaveBeenCalled();
    // The refund row is void → the deposit is pending again and the gate
    // re-locks.
    await waitFor(() =>
      expect(
        (within(dialog).getByRole('button', { name: 'Proceed to Checkout' }) as HTMLButtonElement).disabled,
      ).toBe(true),
    );
  });

  it('hides Revert refund without payments:manage', async () => {
    mocks.hasPermission.mockImplementation((p: string) => p !== 'payments:manage');
    mocks.payments = [
      depositRow,
      { id: 4, payment_status: 'refunded', payment_type: 'refund', total_amount: 50, payment_method: 'Cash' },
      billPayment,
    ];
    renderModal(false, { deposit_paid: true, deposit_amount: 50 });
    const dialog = await screen.findByRole('dialog');

    await within(dialog).findByText('Deposit refunded');
    expect(within(dialog).queryByRole('button', { name: 'Revert refund' })).toBeNull();
  });

  it('passes the chosen refund method, reference and staff note through to the service', async () => {
    renderModal(false, { deposit_paid: true, deposit_amount: 50 });
    const dialog = await screen.findByRole('dialog');

    selectResolutionOption(dialog, /Refund deposit/i);
    // The record-payment form's "Reference (Optional)"/"Notes (Optional)"
    // fields stay mounted inside their Collapse — scope to the deposit
    // resolution area so only the refund panel's fields match.
    const depositArea = within(dialog).getByRole('radiogroup')
      .parentElement as HTMLElement;
    await selectComboboxOption(
      within(depositArea).getByRole('combobox', { name: /refund method/i }),
      'Bank Transfer',
    );
    fireEvent.change(within(depositArea).getByLabelText(/Reference \(optional\)/i), {
      target: { value: 'RF-9001' },
    });
    fireEvent.change(within(depositArea).getByLabelText(/^Note \(required\)/i), {
      target: { value: 'handed to guest at desk' },
    });
    fireEvent.click(within(depositArea).getByRole('button', { name: 'Refund RM50.00' }));

    // The completed deposit row already covers the mirror — no mint, just
    // the refund carrying the staff-entered reference and note.
    await waitFor(() =>
      expect(mocks.refundDeposit).toHaveBeenCalledWith('42', 'Bank Transfer', 50, {
        transaction_reference: 'RF-9001',
        note: 'handed to guest at desk',
      }),
    );
    expect(mocks.updateBooking).not.toHaveBeenCalled();
  });

  it('gates the refund and forfeit options on payments:refund while cancel stays routed on its own permission', async () => {
    // bookings:update only: cancel auto-routes through the mirror waive and
    // stays enabled; refund/forfeit render disabled with the caption.
    mocks.hasPermission.mockImplementation((p: string) => p === 'bookings:update');
    mocks.payments = [billPayment];
    renderModal(false, { deposit_paid: true, deposit_amount: 50 });
    const dialog = await screen.findByRole('dialog');

    const refundOption = within(dialog).getByRole('radio', { name: /Refund deposit/i });
    const forfeitOption = within(dialog).getByRole('radio', { name: /Forfeit deposit/i });
    const cancelOption = within(dialog).getByRole('radio', { name: /Cancel uncollected deposit/i });
    expect(refundOption.getAttribute('aria-disabled')).toBe('true');
    expect(forfeitOption.getAttribute('aria-disabled')).toBe('true');
    expect(cancelOption.getAttribute('aria-disabled')).toBe('false');
    expect(
      within(dialog).getAllByText('Requires the payments:refund permission'),
    ).toHaveLength(2);

    fireEvent.click(refundOption);
    expect(within(dialog).queryByRole('button', { name: /Refund RM50\.00/ })).toBeNull();
  });

  it('reads "Bill to the company ledger" in the ready strip when the unpaid bill posts to the ledger', async () => {
    // Company billing: an unpaid bill is not a checkout blocker — it posts
    // to the company ledger — so the strip reads ready with ledger wording.
    mocks.payments = [];
    renderModal(false, { deposit_paid: false, company_id: 5, company_name: 'Acme Corp' });
    const dialog = await screen.findByRole('dialog');

    await waitFor(() =>
      expect(
        within(dialog).getByText('Ready for checkout — Bill to the company ledger'),
      ).toBeDefined(),
    );
    expect(
      (within(dialog).getByRole('button', { name: 'Proceed to Checkout' }) as HTMLButtonElement).disabled,
    ).toBe(false);
  });

  it('labels the no-deposit chip "City Ledger - N/A" on a company-billing booking', async () => {
    mocks.payments = [billPayment];
    renderModal(false, { deposit_paid: false, company_id: 5, company_name: 'Acme Corp' });
    const dialog = await screen.findByRole('dialog');

    await waitFor(() => expect(within(dialog).getByText('City Ledger - N/A')).toBeDefined());
    expect(within(dialog).queryByText('No deposit')).toBeNull();
  });

  it('labels the no-deposit chip "No deposit" on a guest-billed booking', async () => {
    mocks.payments = [billPayment];
    renderModal(false, { deposit_paid: false });
    const dialog = await screen.findByRole('dialog');

    await waitFor(() => expect(within(dialog).getByText('No deposit')).toBeDefined());
  });

  it('pre-fills a default refund note and requires one again if it is cleared', async () => {
    renderModal(false, { deposit_paid: true, deposit_amount: 50 });
    const dialog = await screen.findByRole('dialog');

    selectResolutionOption(dialog, /Refund deposit/i);
    const refund = within(dialog).getByRole('button', { name: 'Refund RM50.00' }) as HTMLButtonElement;
    expect(refund.disabled).toBe(false);
    fillRefundNote(dialog, '');
    expect(refund.disabled).toBe(true);
    fillRefundNote(dialog, 'ok');
    expect(refund.disabled).toBe(true);
    fillRefundNote(dialog, 'keycard returned');
    expect(refund.disabled).toBe(false);
  });

  it('hides the void button from users without payments:delete (Void payments)', async () => {
    // create/read/update/refund but no delete — the backend would 403 a void.
    const noVoid = new Set(['payments:create', 'payments:read', 'payments:update', 'payments:refund']);
    mocks.hasPermission.mockImplementation((p: string) => noVoid.has(p));
    renderModal(false, { deposit_paid: true, deposit_amount: 50 });
    const dialog = await screen.findByRole('dialog');

    await waitFor(() => expect(within(dialog).getByText('Deposit held')).toBeDefined());
    expect(within(dialog).queryByTestId('BlockIcon')).toBeNull();
    expect(within(dialog).queryByTestId('DeleteIcon')).toBeNull();
    expect(within(dialog).queryByRole('button', { name: 'Void payment' })).toBeNull();
  });

  it('lets the front desk (payments:delete, no payments:manage) void a posted payment only after a reason is given', async () => {
    // Receptionist since patch 0020: Void payments without payments:manage.
    const receptionist = new Set([
      'payments:create', 'payments:read', 'payments:update', 'payments:refund', 'payments:delete',
    ]);
    mocks.hasPermission.mockImplementation((p: string) => receptionist.has(p));
    mocks.voidPayment.mockReset().mockResolvedValue({ success: true, voided_id: billPayment.id });
    renderModal(false, { deposit_paid: true, deposit_amount: 50 });
    const dialog = await screen.findByRole('dialog');

    fireEvent.click(await within(dialog).findByRole('button', { name: 'Void payment' }));
    const voidDialog = await screen.findByRole('dialog', { name: 'Void payment' });
    // Accurate text: the record is kept and shown as voided.
    expect(within(voidDialog).getByText(/The record is kept on the folio, shown as voided/)).toBeDefined();
    expect(mocks.voidPayment).not.toHaveBeenCalled();
    await submitReasonDialog('Void payment', 'Void payment', '  Duplicate cash entry  ');

    await waitFor(() =>
      expect(mocks.voidPayment).toHaveBeenCalledWith(billPayment.id, 'Duplicate cash entry'),
    );
    expect(mocks.reloadPayments).toHaveBeenCalled();
    // The row is not dropped locally — the reload brings it back voided.
    expect(mocks.setPayments).not.toHaveBeenCalled();
  });

  it('warns in the void dialog when the payment day is already closed by night audit', async () => {
    mocks.hasPermission.mockImplementation((p: string) => p === 'payments:delete');
    mocks.getVoidPreview.mockReset().mockResolvedValue({
      payment_id: billPayment.id,
      original_business_date: '2026-10-16',
      day_closed: true,
      last_closed_audit_date: '2026-10-16',
      reversal_date: '2026-10-17',
    });
    renderModal(false, { deposit_paid: true, deposit_amount: 50 });
    const dialog = await screen.findByRole('dialog');

    fireEvent.click(await within(dialog).findByRole('button', { name: 'Void payment' }));
    const voidDialog = await screen.findByRole('dialog', { name: 'Void payment' });
    const notice = await within(voidDialog).findByTestId('reason-dialog-notice');
    expect(mocks.getVoidPreview).toHaveBeenCalledWith(billPayment.id);
    expect(notice.textContent).toMatch(/^⚠️ Night audit for .*16.* is already closed\./);
    expect(notice.textContent).toContain(`A reversal of RM${Number(billPayment.total_amount).toFixed(2)} will be posted automatically`);
    expect(notice.textContent).toMatch(/17.*'s night audit\. Do not make a manual adjustment for this amount\./);
    expect(mocks.voidPayment).not.toHaveBeenCalled();
  });

  it('shows no closed-day warning when the payment day is still open', async () => {
    mocks.hasPermission.mockImplementation((p: string) => p === 'payments:delete');
    mocks.getVoidPreview.mockReset().mockResolvedValue({
      payment_id: billPayment.id,
      original_business_date: '2026-10-17',
      day_closed: false,
      last_closed_audit_date: '2026-10-16',
      reversal_date: null,
    });
    renderModal(false, { deposit_paid: true, deposit_amount: 50 });
    const dialog = await screen.findByRole('dialog');

    fireEvent.click(await within(dialog).findByRole('button', { name: 'Void payment' }));
    const voidDialog = await screen.findByRole('dialog', { name: 'Void payment' });
    await waitFor(() => expect(mocks.getVoidPreview).toHaveBeenCalledWith(billPayment.id));
    expect(within(voidDialog).queryByTestId('reason-dialog-notice')).toBeNull();
  });

  it('cancelling the reason dialog voids nothing', async () => {
    mocks.hasPermission.mockImplementation((p: string) => p === 'payments:delete');
    renderModal(false, { deposit_paid: true, deposit_amount: 50 });
    const dialog = await screen.findByRole('dialog');

    fireEvent.click(await within(dialog).findByRole('button', { name: 'Void payment' }));
    const voidDialog = await screen.findByRole('dialog', { name: 'Void payment' });
    fireEvent.click(within(voidDialog).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Void payment' })).toBeNull());
    expect(mocks.voidPayment).not.toHaveBeenCalled();
  });

  it('renders refund rows without edit or void controls', async () => {
    mocks.payments = [
      depositRow,
      { id: 4, payment_status: 'refunded', payment_type: 'refund', total_amount: 50, payment_method: 'Cash' },
    ];
    renderModal(false, { deposit_paid: true, deposit_amount: 50 });
    const dialog = await screen.findByRole('dialog');

    await within(dialog).findByText('Deposit refunded');
    expect(within(dialog).queryByTestId('BlockIcon')).toBeNull();
    expect(within(dialog).queryByTestId('DeleteIcon')).toBeNull();
    // Payment-row Edit controls: only the deposit row's method correction
    // (the other EditIcon belongs to the room-rate "Edit rates" button).
    const rowEditIcons = within(dialog)
      .getAllByTestId('EditIcon')
      .filter((icon) => !icon.closest('button')?.textContent?.includes('Edit'));
    expect(rowEditIcons).toHaveLength(1);
  });

  it('shows who approved a guest payment claim on its folio row', async () => {
    mocks.payments = [
      {
        ...billPayment,
        payment_method: 'Bank Transfer',
        approved_by_name: 'Siow Receptionist',
        approved_at: '2026-10-11T13:20:00Z',
      },
    ];
    renderModal(false, { deposit_paid: false });
    const dialog = await screen.findByRole('dialog');

    const stamp = await within(dialog).findByTestId('payment-approved-by');
    expect(stamp.textContent).toMatch(/^Approved by Siow Receptionist · /);
  });

  it('lists voided payments with their reason, who voided them and when', async () => {
    mocks.payments = [
      billPayment,
      {
        id: 7,
        payment_status: 'void',
        payment_type: 'booking',
        total_amount: 95,
        payment_method: 'Cash',
        void_reason: 'Duplicate cash entry',
        voided_by_name: 'Admin User',
        voided_at: '2026-10-11T07:50:30Z',
        void_reversal_date: '2026-10-11',
      },
    ];
    renderModal(false, { deposit_paid: false });
    const dialog = await screen.findByRole('dialog');

    const voided = await within(dialog).findByTestId('voided-payments');
    expect(within(voided).getByText('Voided payments')).toBeDefined();
    expect(within(voided).getByText('Reason: Duplicate cash entry')).toBeDefined();
    expect(within(voided).getByText(/^Voided by Admin User · /)).toBeDefined();
    expect(within(voided).getByText(/^Reversing entry posted on /)).toBeDefined();
    // Voided money never counts toward the bill.
    expect(within(dialog).getByText('Bill balance: RM0.00 — Paid')).toBeDefined();
  });

  it('suppresses the readiness strip in readOnly — a receipt carries no checkout framing', async () => {
    // A held deposit would block checkout, but a read-only receipt should
    // not say "Checkout is not ready" — the strip is suppressed entirely.
    renderModal(false, { deposit_paid: true, deposit_amount: 50 }, { readOnly: true });
    const dialog = await screen.findByRole('dialog');

    await waitFor(() => expect(within(dialog).getByText('Pending resolution')).toBeDefined());
    expect(within(dialog).queryByText(/Checkout is not ready|Ready for checkout/)).toBeNull();
    // Receipt actions only — no checkout gate or resolution controls.
    expect(within(dialog).queryByRole('button', { name: 'Proceed to Checkout' })).toBeNull();
    expect(within(dialog).getByRole('button', { name: 'Print Invoice' })).toBeDefined();
    expect(within(dialog).queryByRole('radiogroup')).toBeNull();
  });
});

describe('CheckoutInvoiceModal OTA upgrade remainder', () => {
  const agodaBooking: Partial<BookingWithDetails> = {
    source: 'online',
    booking_channel_name: 'Agoda',
    booking_channel_type: 'ota',
    booking_channel_settlement_methods: ['Agoda.com'],
    payment_method: 'Agoda.com',
  };
  const roomMethodCombobox = (dialog: HTMLElement) =>
    within(dialog).getByTestId('room-payment-method').parentElement!.querySelector('[role="combobox"]') as HTMLElement;

  beforeEach(() => {
    mocks.recordPayment.mockReset().mockResolvedValue({ id: 9 });
    mocks.hasPermission.mockReset().mockReturnValue(true);
  });

  afterEach(() => {
    cleanup();
  });

  it('offers only the channel tender before the Agoda payout is recorded', async () => {
    mocks.payments = [];
    renderModal(false, agodaBooking);
    const dialog = await paymentDialog();
    await waitFor(() => expect((within(dialog).getByTestId('room-payment-method') as HTMLInputElement).value).toBe('Agoda.com'));
    expect(roomMethodCombobox(dialog).getAttribute('aria-disabled')).toBe('true');
    expect(within(dialog).queryByTestId('desk-remainder-hint')).toBeNull();
  });

  it('collects the upgrade difference with a desk tender after the Agoda payout', async () => {
    mocks.payments = [
      { id: 5, payment_status: 'completed', payment_type: 'booking', total_amount: 60, payment_method: 'Agoda.com' } as CheckoutPaymentRecord,
    ];
    renderModal(false, agodaBooking);
    const dialog = await paymentDialog();
    await waitFor(() => expect((within(dialog).getByTestId('room-payment-method') as HTMLInputElement).value).toBe('Cash'));
    expect(within(dialog).getByTestId('desk-remainder-hint').textContent).toContain('Upgrade difference: collect at the desk');

    fireEvent.mouseDown(roomMethodCombobox(dialog));
    const options = (await screen.findAllByRole('option')).map((o) => o.textContent);
    expect(options).toEqual(['Agoda.com', 'Cash', 'Bank Transfer']);
    fireEvent.click(screen.getByRole('option', { name: 'Cash' }));

    fireEvent.change(within(dialog).getByRole('spinbutton'), { target: { value: '40' } });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Record Payment' }));
    await waitFor(() => expect(mocks.recordPayment).toHaveBeenCalledTimes(1));
    expect(mocks.recordPayment.mock.calls[0][0]).toMatchObject({ payment_method: 'Cash', amount: 40 });
  });
});

describe('CheckoutInvoiceModal payment date adjustment', () => {
  const completedBillPayment: CheckoutPaymentRecord = {
    id: 51,
    payment_status: 'completed',
    payment_type: 'booking',
    payment_method: 'Master Card',
    total_amount: '105.00',
    payment_date: '2026-12-16',
    created_at: '2026-12-16T04:00:00Z',
  };

  beforeEach(() => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    vi.setSystemTime(new Date('2026-12-16T10:00:00Z'));
    mocks.payments = [completedBillPayment];
    mocks.paymentsLoadError = false;
    mocks.editableDailyRates = {};
    mocks.paymentMethods = ['Cash', 'Master Card'];
    mocks.getBookingById.mockReset().mockResolvedValue(null);
    mocks.getVoidPreview.mockReset().mockResolvedValue({
      payment_id: 51,
      original_business_date: '2026-12-16',
      day_closed: false,
      last_closed_audit_date: '2026-12-15',
      reversal_date: null,
    });
    mocks.adjustPaymentDate.mockReset();
    mocks.reloadPayments.mockReset().mockResolvedValue(undefined);
    mocks.setPayments.mockReset();
  });

  afterEach(() => {
    vi.useRealTimers();
    cleanup();
  });

  it('shows Change payment date on readOnly checked-out invoices only for payments:manage and updates the row', async () => {
    mocks.hasPermission.mockImplementation((p: string) => p === 'payments:manage');
    const updatedRow: CheckoutPaymentRecord = {
      ...completedBillPayment,
      payment_date: '2026-12-15',
      created_at: '2026-12-15T04:00:00Z',
      date_adjusted_from: '2026-12-16',
      date_adjusted_by_name: 'Manager User',
      date_adjusted_at: '2026-12-16T10:00:00Z',
      date_adjusted_notes: 'Settled on Dec 15 terminal batch',
    };
    mocks.adjustPaymentDate.mockResolvedValue(updatedRow);
    mocks.reloadPayments.mockImplementation(async () => {
      mocks.payments = [updatedRow];
    });

    const { rerenderModal } = renderModal(false, { status: 'checked_out' }, { readOnly: true });
    const dialog = await screen.findByRole('dialog');

    const changeDateBtn = await within(dialog).findByRole('button', { name: 'Change payment date' });
    // Read-only receipt still hides regular Edit and Void buttons.
    expect(within(dialog).queryByRole('button', { name: 'Edit payment' })).toBeNull();
    expect(within(dialog).queryByRole('button', { name: 'Void payment' })).toBeNull();

    fireEvent.click(changeDateBtn);
    const adjustDialog = await screen.findByRole('dialog', { name: 'Change Payment Date' });
    fireEvent.change(within(adjustDialog).getByTestId('adjust-date-input'), {
      target: { value: '2026-12-15' },
    });
    fireEvent.change(within(adjustDialog).getByTestId('adjust-date-notes'), {
      target: { value: 'Settled on Dec 15 terminal batch' },
    });
    fireEvent.change(within(adjustDialog).getByTestId('adjust-date-password'), {
      target: { value: 'mgr-pass' },
    });
    fireEvent.click(within(adjustDialog).getByRole('button', { name: 'Confirm Date Change' }));

    await waitFor(() => expect(mocks.adjustPaymentDate).toHaveBeenCalledTimes(1));
    expect(mocks.adjustPaymentDate).toHaveBeenCalledWith(51, {
      payment_date: '2026-12-15',
      notes: 'Settled on Dec 15 terminal batch',
      password: 'mgr-pass',
    });
    await waitFor(() => expect(mocks.reloadPayments).toHaveBeenCalled());

    rerenderModal({ status: 'checked_out' });
    const stamp = await within(dialog).findByTestId('payment-date-adjusted');
    expect(stamp.textContent).toContain('Manager User');
    expect(stamp.textContent).toContain('Settled on Dec 15 terminal batch');
  });

  it('hides Change payment date for front-desk users without payments:manage and on deposit/voided rows and ledger view', async () => {
    const receptionist = new Set(['payments:create', 'payments:read', 'payments:update', 'payments:delete']);
    mocks.hasPermission.mockImplementation((p: string) => receptionist.has(p));

    renderModal(false, { status: 'checked_out' }, { readOnly: true });
    const dialog = await screen.findByRole('dialog');
    await within(dialog).findByText('Master Card');
    expect(within(dialog).queryByRole('button', { name: 'Change payment date' })).toBeNull();
    cleanup();

    // Even with payments:manage: deposit, voided, and ledger views do not offer Change payment date.
    mocks.hasPermission.mockImplementation((p: string) => p === 'payments:manage');
    mocks.payments = [
      { id: 52, payment_status: 'completed', payment_type: 'deposit', total_amount: 50, payment_method: 'Cash' },
      { id: 53, payment_status: 'void', payment_type: 'booking', total_amount: 105, payment_method: 'Cash' },
    ];
    renderModal(false, { status: 'checked_out' }, { readOnly: true });
    const d2 = await screen.findByRole('dialog');
    await within(d2).findByText('Deposit held');
    expect(within(d2).queryByRole('button', { name: 'Change payment date' })).toBeNull();
    cleanup();

    mocks.payments = [completedBillPayment];
    renderModal(true, { status: 'checked_out' }, { readOnly: true });
    const d3 = await screen.findByRole('dialog');
    await within(d3).findByText('Master Card');
    expect(within(d3).queryByRole('button', { name: 'Change payment date' })).toBeNull();
  });
});
