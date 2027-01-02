import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import type { RatePlan } from '../types';
import { RatePlanDialog } from './RatePlanDialog';

const existingPlan: RatePlan = {
  id: 7,
  name: 'Holiday Rate',
  code: 'HOL',
  description: null,
  plan_type: 'seasonal',
  adjustment_type: 'override',
  adjustment_value: '300.00',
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
  blackout_dates: ['2026-12-25', '2026-12-31'],
  is_active: true,
  priority: 5,
  created_at: '2026-01-01T00:00:00Z',
  updated_at: '2026-01-01T00:00:00Z',
};

describe('RatePlanDialog blackout_dates editing', () => {
  afterEach(cleanup);

  it('displays existing blackout_dates and submits edited list', () => {
    const onSubmit = vi.fn();
    render(
      <RatePlanDialog
        open
        plan={existingPlan}
        saving={false}
        onClose={vi.fn()}
        onSubmit={onSubmit}
      />,
    );

    expect(screen.getByText('Dec 25, 2026')).toBeTruthy();
    expect(screen.getByText('Dec 31, 2026')).toBeTruthy();

    // Remove Dec 25 via chip delete button
    const deleteIcons = screen.getAllByTestId('CancelIcon');
    fireEvent.click(deleteIcons[0]);

    expect(screen.queryByText('Dec 25, 2026')).toBeNull();
    expect(screen.getByText('Dec 31, 2026')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Save changes' }));
    expect(onSubmit).toHaveBeenCalledTimes(1);
    expect(onSubmit.mock.calls[0][0].blackout_dates).toEqual(['2026-12-31']);
  });
});
