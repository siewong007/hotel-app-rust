import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({
  getVoidPreview: vi.fn(),
  adjustPaymentDate: vi.fn(),
}));

vi.mock('../../../api/invoices.service', () => ({
  InvoicesService: {
    getVoidPreview: (...args: unknown[]) => mocks.getVoidPreview(...args),
    adjustPaymentDate: (...args: unknown[]) => mocks.adjustPaymentDate(...args),
  },
}));

vi.mock('../../../hooks/useCurrency', () => ({
  useCurrency: () => ({ format: (amount: number) => `RM${Number(amount).toFixed(2)}`, symbol: 'RM' }),
}));

import AdjustPaymentDateDialog from './AdjustPaymentDateDialog';
import type { CheckoutPaymentRecord } from '../types';

const samplePayment: CheckoutPaymentRecord = {
  id: 42,
  payment_status: 'completed',
  payment_type: 'booking',
  payment_method: 'Master Card',
  total_amount: '105.00',
  payment_date: '2026-12-16',
  created_at: '2026-12-16T04:00:00Z',
};

function renderDialog(
  payment: CheckoutPaymentRecord | null = samplePayment,
  overrides: Partial<React.ComponentProps<typeof AdjustPaymentDateDialog>> = {},
) {
  const props = {
    open: true,
    payment,
    onClose: vi.fn(),
    onSuccess: vi.fn(),
    ...overrides,
  };
  render(<AdjustPaymentDateDialog {...props} />);
  const dialog = screen.getByRole('dialog', { name: 'Change Payment Date' });
  return { props, dialog };
}

describe('AdjustPaymentDateDialog', () => {
  beforeEach(() => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    vi.setSystemTime(new Date('2026-12-16T10:00:00Z'));
    mocks.getVoidPreview.mockReset().mockResolvedValue({
      payment_id: 42,
      original_business_date: '2026-12-16',
      day_closed: false,
      last_closed_audit_date: '2026-12-15',
      reversal_date: null,
    });
    mocks.adjustPaymentDate.mockReset();
  });

  afterEach(() => {
    vi.useRealTimers();
    cleanup();
  });

  it('requires a different non-future date, >=3 char notes, and password before enabling submit', async () => {
    const { dialog } = renderDialog();
    const submit = within(dialog).getByRole('button', { name: 'Confirm Date Change' }) as HTMLButtonElement;
    const dateInput = within(dialog).getByTestId('adjust-date-input');
    const notesInput = within(dialog).getByTestId('adjust-date-notes');
    const passwordInput = within(dialog).getByTestId('adjust-date-password');

    // Starts with current date selected -> disabled even with notes + password.
    fireEvent.change(notesInput, { target: { value: 'Bank settlement cutoff' } });
    fireEvent.change(passwordInput, { target: { value: 'secret-pass' } });
    expect(submit.disabled).toBe(true);
    expect(within(dialog).getByText('Choose a different date from the current payment date.')).toBeDefined();

    // Future date -> blocked.
    fireEvent.change(dateInput, { target: { value: '2026-12-17' } });
    expect(submit.disabled).toBe(true);
    expect(within(dialog).getByText('Payment date cannot be in the future.')).toBeDefined();

    // Valid past date + short notes -> blocked.
    fireEvent.change(dateInput, { target: { value: '2026-12-15' } });
    fireEvent.change(notesInput, { target: { value: 'ab' } });
    expect(submit.disabled).toBe(true);

    // Valid notes, empty password -> blocked.
    fireEvent.change(notesInput, { target: { value: 'Bank settlement cutoff' } });
    fireEvent.change(passwordInput, { target: { value: '' } });
    expect(submit.disabled).toBe(true);

    // All valid -> enabled.
    fireEvent.change(passwordInput, { target: { value: 'secret-pass' } });
    expect(submit.disabled).toBe(false);
  });

  it('shows live closed Night Audit warnings when moving into, out of, or between closed days', async () => {
    const { dialog } = renderDialog();
    await waitFor(() => expect(mocks.getVoidPreview).toHaveBeenCalledWith(42));

    // Open day (12-16) -> closed day (12-15).
    const dateInput = within(dialog).getByTestId('adjust-date-input');
    fireEvent.change(dateInput, { target: { value: '2026-12-15' } });
    const warningTo = await within(dialog).findByTestId('adjust-date-closed-warning');
    expect(warningTo.textContent).toContain('already closed');
    expect(warningTo.textContent).toContain('Moving this payment into');

    // Closed day (12-14) -> another closed day (12-15).
    mocks.getVoidPreview.mockResolvedValueOnce({
      payment_id: 42,
      original_business_date: '2026-12-14',
      day_closed: true,
      last_closed_audit_date: '2026-12-15',
      reversal_date: '2026-12-16',
    });
    cleanup();
    const { dialog: d2 } = renderDialog({
      ...samplePayment,
      payment_date: '2026-12-14',
      created_at: '2026-12-14T04:00:00Z',
    });
    const warningFrom = await within(d2).findByTestId('adjust-date-closed-warning');
    expect(warningFrom.textContent).toContain('Moving this payment out');

    fireEvent.change(within(d2).getByTestId('adjust-date-input'), { target: { value: '2026-12-15' } });
    const warningBoth = await within(d2).findByTestId('adjust-date-closed-warning');
    expect(warningBoth.textContent).toContain('both');
  });

  it('submits exact payload (preserving password whitespace) and closes on success', async () => {
    const updated: CheckoutPaymentRecord = {
      ...samplePayment,
      payment_date: '2026-12-15',
      created_at: '2026-12-15T04:00:00Z',
      date_adjusted_from: '2026-12-16',
      date_adjusted_by_name: 'Manager',
      date_adjusted_notes: 'Card batch settled Dec 15',
    };
    mocks.adjustPaymentDate.mockResolvedValue(updated);

    const { props, dialog } = renderDialog();
    fireEvent.change(within(dialog).getByTestId('adjust-date-input'), {
      target: { value: '2026-12-15' },
    });
    fireEvent.change(within(dialog).getByTestId('adjust-date-notes'), {
      target: { value: '  Card batch settled Dec 15  ' },
    });
    fireEvent.change(within(dialog).getByTestId('adjust-date-password'), {
      target: { value: ' Pass With Space ' },
    });
    fireEvent.change(within(dialog).getByTestId('adjust-date-totp'), {
      target: { value: ' 123456 ' },
    });

    fireEvent.click(within(dialog).getByRole('button', { name: 'Confirm Date Change' }));

    await waitFor(() => expect(mocks.adjustPaymentDate).toHaveBeenCalledTimes(1));
    expect(mocks.adjustPaymentDate).toHaveBeenCalledWith(42, {
      payment_date: '2026-12-15',
      notes: '  Card batch settled Dec 15  ',
      password: ' Pass With Space ',
      totp_code: '123456',
    });
    await waitFor(() => expect(props.onSuccess).toHaveBeenCalledWith(updated));
    expect(props.onClose).toHaveBeenCalledTimes(1);
  });

  it('keeps dialog open and shows inline error when API rejects credentials', async () => {
    mocks.adjustPaymentDate.mockRejectedValue(
      new Error('Re-authentication failed — check your password and try again.'),
    );

    const { props, dialog } = renderDialog();
    fireEvent.change(within(dialog).getByTestId('adjust-date-input'), {
      target: { value: '2026-12-15' },
    });
    fireEvent.change(within(dialog).getByTestId('adjust-date-notes'), {
      target: { value: 'Shift cutoff adjustment' },
    });
    fireEvent.change(within(dialog).getByTestId('adjust-date-password'), {
      target: { value: 'wrong-pass' },
    });
    fireEvent.click(within(dialog).getByRole('button', { name: 'Confirm Date Change' }));

    const alert = await within(dialog).findByText(
      'Re-authentication failed — check your password and try again.',
    );
    expect(alert).toBeDefined();
    expect(props.onSuccess).not.toHaveBeenCalled();
    expect(props.onClose).not.toHaveBeenCalled();
    expect((within(dialog).getByTestId('adjust-date-notes') as HTMLInputElement).value).toBe(
      'Shift cutoff adjustment',
    );
  });
});
