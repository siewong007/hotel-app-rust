// @vitest-environment jsdom
import { cleanup, fireEvent, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { expectNoAxeViolations } from '../../../test/axe';
import { renderPage } from '../../../test/renderPage';

const mocks = vi.hoisted(() => ({
  getAnalytics: vi.fn(),
  listTariffs: vi.fn(),
  createTariff: vi.fn(),
  listMeters: vi.fn(),
  listReadings: vi.fn(),
  recordReading: vi.fn(),
  acknowledgeReading: vi.fn(),
  listBills: vi.fn(),
  approveBill: vi.fn(),
  payBill: vi.fn(),
  getAllRooms: vi.fn(),
}));

vi.mock('../../../api/utilities.service', () => ({
  UtilitiesService: {
    getAnalytics: mocks.getAnalytics,
    listTariffs: mocks.listTariffs,
    createTariff: mocks.createTariff,
    updateTariff: vi.fn(),
    deleteTariff: vi.fn(),
    listMeters: mocks.listMeters,
    createMeter: vi.fn(),
    updateMeter: vi.fn(),
    deleteMeter: vi.fn(),
    listReadings: mocks.listReadings,
    recordReading: mocks.recordReading,
    acknowledgeReading: mocks.acknowledgeReading,
    listBills: mocks.listBills,
    createBill: vi.fn(),
    updateBill: vi.fn(),
    deleteBill: vi.fn(),
    approveBill: mocks.approveBill,
    payBill: mocks.payBill,
  },
}));

vi.mock('../../../api/rooms.service', () => ({
  RoomsService: {
    getAllRooms: mocks.getAllRooms,
  },
}));

vi.mock('../../../components/charts/HotelBarChart', () => ({
  HotelBarChart: () => <div data-testid="mock-bar-chart" />,
}));

vi.mock('../../../components/charts/HotelLineChart', () => ({
  HotelLineChart: () => <div data-testid="mock-line-chart" />,
}));

import UtilitiesPage from './UtilitiesPage';

const METER = {
  id: 1,
  meter_number: 'ELEC-MAIN-01',
  name: 'Main Switchboard',
  utility_type: 'electricity',
  unit: 'kWh',
  scope: 'property',
  room_id: null,
  room_number: null,
  floor: null,
  location: 'Basement',
  provider_name: 'TNB',
  provider_account: 'ACC-1',
  tariff_id: 1,
  tariff_name: 'Commercial C1',
  tariff_code: 'TNB-C1',
  max_daily_usage: '2000',
  vacant_threshold: null,
  is_active: true,
  notes: null,
  latest_reading_value: '1200',
  latest_reading_at: '2026-12-10T08:00:00Z',
  created_by: 1,
  updated_by: 1,
  created_at: '2026-12-01T00:00:00Z',
  updated_at: '2026-12-10T08:00:00Z',
};

const ANOMALY_READING = {
  id: 55,
  meter_id: 1,
  meter_number: 'ELEC-MAIN-01',
  meter_name: 'Main Switchboard',
  utility_type: 'electricity',
  unit: 'kWh',
  scope: 'property',
  room_id: null,
  room_number: null,
  reading_at: '2026-12-11T08:00:00Z',
  reading_value: '5200',
  previous_reading: '1200',
  consumption: '4000',
  estimated_cost: '2120.00',
  is_anomaly: true,
  anomaly_reason: 'above_daily_max',
  anomaly_acknowledged_by: null,
  anomaly_acknowledged_at: null,
  photo_url: null,
  notes: null,
  recorded_by: 1,
  idempotency_key: 'idem-55',
  created_at: '2026-12-11T08:00:00Z',
  updated_at: '2026-12-11T08:00:00Z',
};

const BILL = {
  id: 9,
  bill_code: 'UTIL-202612-AA11',
  utility_type: 'electricity',
  provider_name: 'TNB',
  invoice_number: 'INV-881',
  period_start: '2026-11-01',
  period_end: '2026-11-30',
  billed_consumption: '15000',
  unit: 'kWh',
  subtotal_amount: '7500.00',
  tax_amount: '450.00',
  total_amount: '7950.00',
  currency: 'MYR',
  due_date: '2026-12-20',
  status: 'pending',
  paid_at: null,
  payment_reference: null,
  notes: null,
  meter_ids: [1],
  created_by: 1,
  updated_by: 1,
  approved_by: null,
  created_at: '2026-12-01T00:00:00Z',
  updated_at: '2026-12-01T00:00:00Z',
};

const TARIFF = {
  id: 1,
  code: 'TNB-C1',
  name: 'Commercial C1',
  utility_type: 'electricity',
  unit: 'kWh',
  rate_per_unit: '0.50',
  fixed_monthly_charge: '100.00',
  tax_rate: '0.06',
  currency: 'MYR',
  effective_from: '2026-01-01',
  effective_to: null,
  tier_config_json: [
    { up_to: 500, rate_per_unit: 0.45 },
    { up_to: null, rate_per_unit: 0.6 },
  ],
  is_active: true,
  notes: null,
  created_by: 1,
  updated_by: 1,
  created_at: '2026-01-01T00:00:00Z',
  updated_at: '2026-01-01T00:00:00Z',
};

describe('UtilitiesPage', () => {
  beforeEach(() => {
    mocks.getAnalytics.mockResolvedValue({
      months: 6,
      active_meters: 1,
      unacknowledged_anomalies: 1,
      overdue_bills_count: 0,
      overdue_bills_total: '0.00',
      total_cost: '7950.00',
      total_occupied_nights: 200,
      cpor: '39.75',
      total_kwh: '15000',
      total_m3: '0',
      kwh_per_occupied_night: '75.0',
      m3_per_occupied_night: '0.0',
      monthly_series: [
        {
          month: '2026-11',
          occupied_nights: 200,
          total_cost: '7950.00',
          billed_cost: '7950.00',
          estimated_cost: '0.00',
          cpor: '39.75',
          kwh: '15000',
          m3: '0',
          kwh_per_occupied_night: '75.0',
          m3_per_occupied_night: '0.0',
          by_utility_type: [
            {
              utility_type: 'electricity',
              unit: 'kWh',
              consumption: '15000',
              reading_consumption: '0',
              billed_consumption: '15000',
              estimated_cost: '0.00',
              billed_cost: '7950.00',
              total_cost: '7950.00',
            },
          ],
        },
      ],
      by_utility_type: [
        {
          utility_type: 'electricity',
          unit: 'kWh',
          consumption: '15000',
          billed_cost: '7950.00',
          estimated_cost: '0.00',
          total_cost: '7950.00',
        },
      ],
    });
    mocks.listMeters.mockResolvedValue([METER]);
    mocks.listReadings.mockResolvedValue([ANOMALY_READING]);
    mocks.listBills.mockResolvedValue([BILL]);
    mocks.listTariffs.mockResolvedValue([TARIFF]);
    mocks.getAllRooms.mockResolvedValue([]);
    mocks.recordReading.mockResolvedValue(ANOMALY_READING);
    mocks.acknowledgeReading.mockResolvedValue({
      ...ANOMALY_READING,
      anomaly_acknowledged_at: '2026-12-11T09:00:00Z',
    });
    mocks.approveBill.mockResolvedValue({ ...BILL, status: 'approved' });
    mocks.payBill.mockResolvedValue({ ...BILL, status: 'paid' });
  });

  afterEach(() => {
    cleanup();
    vi.clearAllMocks();
  });

  it('renders CPOR analytics, charts, and passes axe accessibility scan', async () => {
    const { container } = renderPage(<UtilitiesPage />, {
      auth: { permissions: ['maintenance:read', 'maintenance:write', 'maintenance:manage'] },
    });
    expect(await screen.findByText('Utility Management')).toBeTruthy();
    expect(screen.getByTestId('mock-bar-chart')).toBeTruthy();
    expect(screen.getByTestId('mock-line-chart')).toBeTruthy();
    await expectNoAxeViolations(container);
  });

  it('records meter reading from Meters quick action and acknowledges anomaly in Readings', async () => {
    renderPage(<UtilitiesPage />, {
      auth: { permissions: ['maintenance:read', 'maintenance:write', 'maintenance:manage'] },
    });
    await screen.findByText('Utility Management');

    fireEvent.click(screen.getByRole('tab', { name: /Meters/i }));
    expect(await screen.findByText('ELEC-MAIN-01')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: '+ Record Reading' }));

    const valueInput = await screen.findByLabelText(/Reading Value/i);
    fireEvent.change(valueInput, { target: { value: '1350' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));

    await waitFor(() => {
      expect(mocks.recordReading).toHaveBeenCalledWith(
        1,
        expect.objectContaining({
          reading_value: '1350',
          idempotency_key: expect.any(String),
        }),
      );
      expect(screen.queryByRole('dialog')).toBeNull();
    });

    fireEvent.click(screen.getByRole('tab', { name: /Readings & Anomalies/i }));
    expect(await screen.findByText('Above Daily Max')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Acknowledge' }));
    const notesInput = await screen.findByLabelText(/Resolution Notes/i);
    fireEvent.change(notesInput, { target: { value: 'Chiller test run' } });
    fireEvent.click(screen.getAllByRole('button', { name: 'Acknowledge' }).at(-1)!);

    await waitFor(() => {
      expect(mocks.acknowledgeReading).toHaveBeenCalledWith(55, { notes: 'Chiller test run' });
    });
  });

  it('hides write/manage actions for read-only maintenance users', async () => {
    renderPage(<UtilitiesPage />, {
      auth: { permissions: ['maintenance:read'] },
    });
    await screen.findByText('Utility Management');

    fireEvent.click(screen.getByRole('tab', { name: /Meters/i }));
    await screen.findByText('ELEC-MAIN-01');
    expect(screen.queryByRole('button', { name: 'Add Meter' })).toBeNull();
    expect(screen.queryByRole('button', { name: '+ Record Reading' })).toBeNull();

    fireEvent.click(screen.getByRole('tab', { name: /Tariffs/i }));
    await screen.findByText('TNB-C1');
    expect(screen.queryByRole('button', { name: 'Add Tariff' })).toBeNull();
  });
});
