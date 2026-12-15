// @vitest-environment jsdom
import { cleanup, fireEvent, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { expectNoAxeViolations } from '../../../test/axe';
import { renderPage } from '../../../test/renderPage';

const mocks = vi.hoisted(() => ({
  listHandovers: vi.fn(),
  createHandover: vi.fn(),
  acknowledgeHandover: vi.fn(),
  resolveHandover: vi.fn(),
  listCashierShifts: vi.fn(),
  getCurrentCashierShift: vi.fn(),
  openCashierShift: vi.fn(),
  closeCashierShift: vi.fn(),
  verifyCashierShift: vi.fn(),
}));

vi.mock('../../../api/shifts.service', () => ({
  ShiftsService: {
    listHandovers: mocks.listHandovers,
    createHandover: mocks.createHandover,
    updateHandover: vi.fn(),
    acknowledgeHandover: mocks.acknowledgeHandover,
    resolveHandover: mocks.resolveHandover,
    deleteHandover: vi.fn(),
    listCashierShifts: mocks.listCashierShifts,
    getCurrentCashierShift: mocks.getCurrentCashierShift,
    openCashierShift: mocks.openCashierShift,
    closeCashierShift: mocks.closeCashierShift,
    verifyCashierShift: mocks.verifyCashierShift,
  },
}));

import ShiftsPage from './ShiftsPage';

const HANDOVERS = {
  items: [
    {
      id: 1,
      shift_date: '2026-12-16',
      shift_name: 'morning',
      category: 'vip',
      priority: 'high',
      title: 'VIP arriving at 15:00',
      body: 'Room 402 fruit basket ready',
      room_id: 402,
      room_number: '402',
      booking_id: 12,
      booking_number: 'BK-12',
      is_pinned: true,
      status: 'open',
      created_by: 1,
      created_by_name: 'Alice',
      acknowledged_by: null,
      acknowledged_by_name: null,
      acknowledged_at: null,
      resolved_by: null,
      resolved_by_name: null,
      resolved_at: null,
      created_at: '2026-12-16T01:00:00Z',
      updated_at: '2026-12-16T01:00:00Z',
    },
  ],
  total: 1,
  page: 1,
  page_size: 100,
};

const CASHIER_SHIFT = {
  id: 9,
  shift_date: '2026-12-16',
  shift_name: 'morning',
  drawer_code: 'FRONT_DESK_1',
  cashier_user_id: 1,
  cashier_name: 'Alice',
  status: 'open',
  opening_float: '200.00',
  expected_cash: '150.00',
  expected_card: '300.00',
  expected_bank_transfer: '0.00',
  expected_other: '0.00',
  counted_cash: null,
  cash_variance: null,
  closing_notes: null,
  opened_at: '2026-12-16T00:00:00Z',
  closed_at: null,
  verified_by: null,
  verified_by_name: null,
  verified_at: null,
  created_at: '2026-12-16T00:00:00Z',
  updated_at: '2026-12-16T00:00:00Z',
};

describe('ShiftsPage', () => {
  beforeEach(() => {
    mocks.listHandovers.mockResolvedValue(HANDOVERS);
    mocks.createHandover.mockResolvedValue(HANDOVERS.items[0]);
    mocks.acknowledgeHandover.mockResolvedValue({ ...HANDOVERS.items[0], status: 'acknowledged' });
    mocks.listCashierShifts.mockResolvedValue({ items: [CASHIER_SHIFT], total: 1, page: 1, page_size: 50 });
    mocks.getCurrentCashierShift.mockResolvedValue({ shift: CASHIER_SHIFT, open_shifts: [CASHIER_SHIFT] });
    mocks.closeCashierShift.mockResolvedValue({ ...CASHIER_SHIFT, status: 'closed', counted_cash: '350.00', cash_variance: '0.00' });
  });

  afterEach(() => {
    cleanup();
    vi.clearAllMocks();
  });

  it('renders handover logbook and passes axe scan', async () => {
    const { container } = renderPage(<ShiftsPage />);
    expect(await screen.findByText('VIP arriving at 15:00', {}, { timeout: 5000 })).toBeTruthy();
    await expectNoAxeViolations(container);
  });

  it('switches to Cashier Drawer Shifts tab and closes shift with variance preview', async () => {
    renderPage(<ShiftsPage />);
    await screen.findByText('VIP arriving at 15:00');

    fireEvent.click(screen.getByRole('tab', { name: /Cashier Drawer Shifts/i }));
    expect(await screen.findByText(/Active Drawer Summary/i)).toBeTruthy();

    const closeButtons = await screen.findAllByRole('button', { name: 'Close shift' });
    fireEvent.click(closeButtons[0]);
    expect(await screen.findByText(/Projected variance/i)).toBeTruthy();
    fireEvent.click(screen.getAllByRole('button', { name: 'Close shift' }).at(-1)!);

    await waitFor(() => {
      expect(mocks.closeCashierShift).toHaveBeenCalledWith(9, expect.objectContaining({ counted_cash: '350.00' }));
    });
  });
});
