import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { RatePlan, RatePlanRestriction } from '../types';

const mocks = vi.hoisted(() => ({
  restrictions: [] as RatePlanRestriction[],
  upsertMutateAsync: vi.fn(),
  deleteMutateAsync: vi.fn(),
}));

vi.mock('../hooks/useRateRestrictions', () => ({
  useRatePlanRestrictions: () => ({
    data: mocks.restrictions,
    isLoading: false,
    isError: false,
    refetch: vi.fn(),
  }),
  useRateRestrictionMutations: () => ({
    upsertRestrictions: { mutateAsync: mocks.upsertMutateAsync, isPending: false },
    deleteRestriction: { mutateAsync: mocks.deleteMutateAsync, isPending: false },
  }),
}));

import { RateRestrictionsPanel } from './RateRestrictionsPanel';

const samplePlan: RatePlan = {
  id: 3,
  name: 'Peak Season',
  code: 'PEAK',
  description: null,
  plan_type: 'seasonal',
  adjustment_type: 'override',
  adjustment_value: '250.00',
  valid_from: null,
  valid_to: null,
  applies_monday: true,
  applies_tuesday: true,
  applies_wednesday: true,
  applies_thursday: true,
  applies_friday: true,
  applies_saturday: true,
  applies_sunday: true,
  min_nights: 1,
  max_nights: null,
  min_advance_booking: 0,
  max_advance_booking: null,
  blackout_dates: ['2026-12-31'],
  is_active: true,
  priority: 10,
  created_at: '2026-01-01T00:00:00Z',
  updated_at: '2026-01-01T00:00:00Z',
};

const sampleRestriction: RatePlanRestriction = {
  id: 9,
  rate_plan_id: 3,
  restriction_date: '2026-12-25',
  stop_sell: true,
  closed_to_arrival: true,
  closed_to_departure: false,
  min_stay_override: 2,
  max_stay_override: 5,
  notes: 'Christmas peak',
  updated_by: 1,
  created_at: '2026-12-01T00:00:00Z',
  updated_at: '2026-12-01T00:00:00Z',
};

describe('RateRestrictionsPanel', () => {
  beforeEach(() => {
    mocks.restrictions = [sampleRestriction];
    mocks.upsertMutateAsync.mockReset().mockResolvedValue([sampleRestriction]);
    mocks.deleteMutateAsync.mockReset().mockResolvedValue(undefined);
  });

  afterEach(cleanup);

  it('renders active restrictions and deletes one by date', async () => {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <RateRestrictionsPanel
          plans={[samplePlan]}
          selectedPlanId={3}
          onSelectPlan={vi.fn()}
          canManage
        />
      </QueryClientProvider>,
    );

    expect(screen.getAllByText('Christmas peak').length).toBeGreaterThan(0);
    expect(screen.getAllByText('Stop sell').length).toBeGreaterThan(0);
    expect(screen.getAllByText('CTA').length).toBeGreaterThan(0);

    const deleteButtons = screen.getAllByRole('button', {
      name: 'Delete restriction for 2026-12-25',
    });
    fireEvent.click(deleteButtons[0]);

    await waitFor(() => expect(mocks.deleteMutateAsync).toHaveBeenCalledWith('2026-12-25'));
  });

  it('submits updated per-date restrictions and enforces min <= max stay', async () => {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <RateRestrictionsPanel
          plans={[samplePlan]}
          selectedPlanId={3}
          onSelectPlan={vi.fn()}
          canManage
        />
      </QueryClientProvider>,
    );

    const minInput = screen.getByLabelText('Min stay override');
    const maxInput = screen.getByLabelText('Max stay override');
    fireEvent.change(minInput, { target: { value: '5' } });
    fireEvent.change(maxInput, { target: { value: '2' } });

    const submitButton = screen.getByRole('button', { name: 'Apply restrictions' });
    expect((submitButton as HTMLButtonElement).disabled).toBe(true);

    fireEvent.change(minInput, { target: { value: '2' } });
    fireEvent.change(maxInput, { target: { value: '4' } });
    fireEvent.click(screen.getByLabelText('Stop sell'));
    fireEvent.click(screen.getByLabelText('Closed to departure (CTD)'));

    expect((submitButton as HTMLButtonElement).disabled).toBe(false);
    fireEvent.click(submitButton);

    await waitFor(() => expect(mocks.upsertMutateAsync).toHaveBeenCalledTimes(1));
    expect(mocks.upsertMutateAsync.mock.calls[0][0][0]).toMatchObject({
      stop_sell: true,
      closed_to_arrival: false,
      closed_to_departure: true,
      min_stay_override: 2,
      max_stay_override: 4,
    });
  });
});
