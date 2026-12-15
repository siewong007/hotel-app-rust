import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import type { RevenueForecast, RevenuePace } from '../types';

const mocks = vi.hoisted(() => ({
  forecastSpy: vi.fn(),
  paceSpy: vi.fn(),
  forecastData: undefined as RevenueForecast | undefined,
  paceData: undefined as RevenuePace | undefined,
}));

vi.mock('../hooks/useRevenueForecastPace', () => ({
  useRevenueForecast: (days: number) => {
    mocks.forecastSpy(days);
    return {
      data: mocks.forecastData,
      isLoading: false,
      isError: false,
      refetch: vi.fn(),
    };
  },
  useRevenuePace: (days: number) => {
    mocks.paceSpy(days);
    return {
      data: mocks.paceData,
      isLoading: false,
      isError: false,
      refetch: vi.fn(),
    };
  },
}));

vi.mock('../../../components/charts', async () => {
  const actual = await vi.importActual<typeof import('../../../components/charts')>(
    '../../../components/charts',
  );
  return {
    ...actual,
    HotelBarChart: () => <div data-testid="otb-bar-chart" />,
    HotelLineChart: () => <div data-testid="otb-line-chart" />,
  };
});

import RevenueForecastPaceView from './RevenueForecastPaceView';

const sampleForecast: RevenueForecast = {
  from: '2026-12-16',
  to: '2027-01-14',
  days: 30,
  currency: 'MYR',
  total_room_nights: 180,
  total_sellable_room_nights: 300,
  avg_occupancy_pct: '60.0',
  total_otb_revenue: '27000.00',
  avg_adr: '150.00',
  avg_revpar: '90.00',
  daily: [
    {
      date: '2026-12-16',
      total_rooms: 12,
      blocked_rooms: 2,
      sellable_rooms: 10,
      rooms_sold: 6,
      occupancy_pct: '60.0',
      otb_revenue: '900.00',
      adr: '150.00',
      revpar: '90.00',
    },
  ],
};

const samplePace: RevenuePace = {
  from: '2026-12-16',
  to: '2027-01-14',
  days: 30,
  currency: 'MYR',
  otb: { bookings: 25, room_nights: 180, revenue: '27000.00' },
  pickup_7d: { bookings: 6, room_nights: 20, revenue: '3200.00' },
  pickup_30d: { bookings: 15, room_nights: 90, revenue: '13500.00' },
  by_room_type: [
    {
      room_type_id: 1,
      room_type_name: 'Deluxe King',
      otb_bookings: 15,
      otb_room_nights: 110,
      otb_revenue: '18000.00',
      pickup_7d_bookings: 4,
      pickup_7d_room_nights: 12,
      pickup_7d_revenue: '2000.00',
      pickup_30d_bookings: 10,
      pickup_30d_room_nights: 60,
      pickup_30d_revenue: '9500.00',
    },
  ],
  by_channel: [
    {
      channel_id: 1,
      channel_name: 'Booking.com',
      channel_type: 'ota',
      otb_bookings: 12,
      otb_room_nights: 80,
      otb_revenue: '12000.00',
      pickup_7d_bookings: 3,
      pickup_7d_room_nights: 10,
      pickup_7d_revenue: '1600.00',
      pickup_30d_bookings: 8,
      pickup_30d_room_nights: 45,
      pickup_30d_revenue: '7000.00',
    },
  ],
};

describe('RevenueForecastPaceView', () => {
  beforeEach(() => {
    mocks.forecastData = sampleForecast;
    mocks.paceData = samplePace;
    mocks.forecastSpy.mockClear();
    mocks.paceSpy.mockClear();
  });

  afterEach(cleanup);

  it('renders KPIs, Nivo charts, and room-type/channel pace tables', () => {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <RevenueForecastPaceView />
      </QueryClientProvider>,
    );

    expect(screen.getByText('60.0%')).toBeTruthy();
    expect(screen.getByTestId('otb-bar-chart')).toBeTruthy();
    expect(screen.getByTestId('otb-line-chart')).toBeTruthy();
    expect(screen.getAllByText('Deluxe King').length).toBeGreaterThan(0);
    expect(screen.getAllByText('Booking.com').length).toBeGreaterThan(0);
  });

  it('switches forecast horizon between 30d, 60d, and 90d', () => {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <RevenueForecastPaceView />
      </QueryClientProvider>,
    );

    expect(mocks.forecastSpy).toHaveBeenCalledWith(30);
    fireEvent.click(screen.getByRole('button', { name: '60d' }));
    expect(mocks.forecastSpy).toHaveBeenCalledWith(60);
    expect(mocks.paceSpy).toHaveBeenCalledWith(60);

    fireEvent.click(screen.getByRole('button', { name: '90d' }));
    expect(mocks.forecastSpy).toHaveBeenCalledWith(90);
    expect(mocks.paceSpy).toHaveBeenCalledWith(90);
  });
});
