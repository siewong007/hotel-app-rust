import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Promotion } from '../types';

const useCampaignPerformanceMock = vi.fn();

vi.mock('../hooks/usePromotionAdmin', () => ({
  useCampaignPerformance: (id: number | null, enabled?: boolean) =>
    useCampaignPerformanceMock(id, enabled),
}));

vi.mock('../../../components/charts/HotelLineChart', () => ({
  HotelLineChart: ({ data }: { data: Array<{ id: string; data: unknown[] }> }) => (
    <div data-testid="nivo-daily-chart" data-series={data.map((s) => s.id).join(',')} />
  ),
}));

import { CampaignPerformanceDrawer } from './CampaignPerformanceDrawer';

const promo: Promotion = {
  id: 7,
  slug: 'summer-deal',
  name: 'Summer Deal',
  status: 'published',
  promotion_kind: 'deal',
  discount_type: 'percentage',
  discount_value: 15,
  currency: 'MYR',
  claimed_count: 10,
  per_guest_limit: 1,
  is_public: true,
  room_type_ids: [],
  version: 1,
  created_at: '2026-10-01T00:00:00Z',
  updated_at: '2026-10-01T00:00:00Z',
};

describe('CampaignPerformanceDrawer', () => {
  afterEach(() => {
    useCampaignPerformanceMock.mockReset();
    cleanup();
  });

  it('renders budget utilization bar and daily_series Nivo chart', () => {
    useCampaignPerformanceMock.mockReturnValue({
      isLoading: false,
      error: null,
      data: {
        promotion_id: 7,
        currency: 'MYR',
        budget_cap: 1000,
        budget_spent: 450,
        budget_utilization_pct: 45,
        vouchers: {
          total: 20,
          available: 10,
          redeemed: 10,
          revoked: 0,
          expired: 0,
          guest_claims: 15,
          admin_issues: 5,
        },
        redemptions: {
          applied: 10,
          reversed: 0,
          gross_subtotal: 3000,
          discount_amount: 450,
          net_total: 2550,
          bookings: 10,
          guests: 9,
          conversion_rate: 0.5,
        },
        per_night: {
          nights: 20,
          gross_amount: 3000,
          discount_amount: 450,
          net_amount: 2550,
        },
        channel_mix: [],
        daily_series: [
          { date: '2026-10-01', redemptions: 4, discount_total: 180, gross_revenue: 1200, net_revenue: 1020 },
          { date: '2026-10-02', redemptions: 6, discount_total: 270, gross_revenue: 1800, net_revenue: 1530 },
        ],
      },
    });

    render(<CampaignPerformanceDrawer open promotion={promo} onClose={vi.fn()} />);

    expect(screen.getByText('45% used')).toBeTruthy();
    expect(screen.getByRole('progressbar', { name: '45% used' })).toBeTruthy();
    const chart = screen.getByTestId('nivo-daily-chart');
    expect(chart.getAttribute('data-series')).toBe('Discounts,Redemptions');
  });
});
