import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { TaxRateSchedule, TaxStayPreview } from '../../../../api/taxSchedules.service';
import TaxSchedulesCard from './TaxSchedulesCard';

const mocks = vi.hoisted(() => ({
  schedules: [] as TaxRateSchedule[],
  preview: null as TaxStayPreview | null,
  createSchedule: vi.fn(),
  updateSchedule: vi.fn(),
}));

vi.mock('../../hooks/useTaxSchedulesQueries', () => ({
  useTaxSchedulesQuery: () => ({ data: mocks.schedules, isLoading: false }),
  useTaxStayPreviewQuery: () => ({
    data: mocks.preview,
    isError: false,
    error: null,
  }),
  useCreateTaxScheduleMutation: () => ({ mutateAsync: mocks.createSchedule, isPending: false }),
  useUpdateTaxScheduleMutation: () => ({ mutateAsync: mocks.updateSchedule, isPending: false }),
}));

const sampleSchedules: TaxRateSchedule[] = [
  {
    id: 1,
    tax_code: 'SERVICE_TAX',
    name: 'Standard Service Tax',
    rate: '8.0000',
    rate_type: 'percentage',
    effective_from: '2000-01-01',
    effective_to: null,
    is_active: true,
    notes: null,
    created_by: null,
    updated_by: null,
    created_at: '2026-12-06T00:00:00Z',
    updated_at: '2026-12-06T00:00:00Z',
  },
];

const samplePreview: TaxStayPreview = {
  check_in: '2032-12-30',
  check_out: '2033-01-02',
  nights: 3,
  total_tourism_tax: '35.00',
  breakdown: [
    { date: '2032-12-30', service_tax_rate: '8.0000', tourism_tax: '10.00' },
    { date: '2032-12-31', service_tax_rate: '8.0000', tourism_tax: '10.00' },
    { date: '2033-01-01', service_tax_rate: '8.0000', tourism_tax: '15.00' },
  ],
};

describe('TaxSchedulesCard', () => {
  beforeEach(() => {
    mocks.schedules = [...sampleSchedules];
    mocks.preview = samplePreview;
    mocks.createSchedule.mockResolvedValue(sampleSchedules[0]);
    mocks.updateSchedule.mockResolvedValue(sampleSchedules[0]);
  });

  afterEach(() => {
    cleanup();
    vi.clearAllMocks();
  });

  it('renders schedules and per-night preview and surfaces 409 overlap errors inline', async () => {
    mocks.createSchedule.mockRejectedValueOnce(
      new Error('Effective date range overlaps with an existing active tax schedule'),
    );

    render(<TaxSchedulesCard canManage={true} currencySymbol="RM" />);
    expect(screen.getByText('Standard Service Tax')).toBeTruthy();
    expect(screen.getByText('RM15.00')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: /add schedule/i }));
    fireEvent.change(screen.getByLabelText(/schedule name/i), {
      target: { value: 'New Rate' },
    });
    fireEvent.click(screen.getByRole('button', { name: /save/i }));

    await waitFor(() => {
      expect(
        screen.getByText('Effective date range overlaps with an existing active tax schedule'),
      ).toBeTruthy();
    });
  });
});
