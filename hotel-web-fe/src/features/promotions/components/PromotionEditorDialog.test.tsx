import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Promotion } from '../types';

vi.mock('../../rooms/hooks', () => ({
  useAllRoomTypes: () => ({
    data: [
      { id: 1, name: 'Deluxe King' },
      { id: 2, name: 'Executive Suite' },
    ],
  }),
}));

vi.mock('../hooks/usePromotionAdmin', () => ({
  useTargetingOptions: () => ({
    data: {
      channels: [{ id: 10, name: 'Direct Web', channel_type: 'direct' }],
      loyalty_tiers: [{ id: 20, code: 'GOLD', name: 'Gold' }],
      rate_plans: [{ id: 30, code: 'BAR', name: 'Best Available Rate' }],
    },
  }),
  useAdminPromotions: () => ({
    data: {
      items: [
        { id: 99, slug: 'other-promo', name: 'Other Promo' },
      ],
    },
  }),
}));

import { PromotionEditorDialog } from './PromotionEditorDialog';

function buildPromotion(): Promotion {
  return {
    id: 5,
    slug: 'multi-room-promo',
    name: 'Multi Room Promo',
    description: 'Valid across two room types',
    terms: null,
    status: 'draft',
    promotion_kind: 'deal',
    discount_type: 'percentage',
    discount_value: 20,
    max_discount_amount: 100,
    currency: 'MYR',
    claimed_count: 0,
    per_guest_limit: 1,
    is_public: true,
    is_cancellable: true,
    room_type_ids: [1, 2],
    booking_channel_ids: [10],
    loyalty_tier_ids: [20],
    budget_cap: 5000,
    budget_spent: 150,
    auto_pause_on_budget: true,
    stacking_mode: 'stackable_with_loyalty',
    exclusion_group: 'SUMMER',
    advance_booking_min_days: 7,
    advance_booking_max_days: 60,
    allowed_checkin_days: [5, 6],
    allowed_stay_days: [5, 6, 7],
    rate_plan_ids: [30],
    excluded_promotion_ids: [99],
    version: 3,
    created_at: '2026-10-01T00:00:00Z',
    updated_at: '2026-10-01T00:00:00Z',
  };
}

describe('PromotionEditorDialog', () => {
  afterEach(cleanup);

  it('preserves multi-select room_type_ids, locked per_guest_limit=1, and Patch 0007 fields', () => {
    const onSave = vi.fn();
    render(
      <PromotionEditorDialog
        open
        promotion={buildPromotion()}
        isSaving={false}
        onClose={vi.fn()}
        onSave={onSave}
      />,
    );

    const perGuestInput = screen.getByLabelText(/Per-guest limit/i) as HTMLInputElement;
    expect(perGuestInput.disabled).toBe(true);
    expect(perGuestInput.value).toBe('1');
    expect(screen.getByText(/MYR 150\.00/)).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Save changes' }));

    expect(onSave).toHaveBeenCalledWith(
      expect.objectContaining({
        room_type_ids: [1, 2],
        per_guest_limit: 1,
        budget_cap: 5000,
        auto_pause_on_budget: true,
        stacking_mode: 'stackable_with_loyalty',
        exclusion_group: 'SUMMER',
        advance_booking_min_days: 7,
        advance_booking_max_days: 60,
        allowed_checkin_days: [5, 6],
        allowed_stay_days: [5, 6, 7],
        rate_plan_ids: [30],
        excluded_promotion_ids: [99],
      }),
    );
  });
});
