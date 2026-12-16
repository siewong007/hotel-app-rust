import { cleanup, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const getPublicEventsMock = vi.fn();

vi.mock('../../../../api/guestPortal.service', () => ({
  GuestPortalService: {
    getPublicEvents: () => getPublicEventsMock(),
  },
}));

import { UpcomingEventsCard } from './UpcomingEventsCard';

describe('UpcomingEventsCard', () => {
  beforeEach(() => {
    getPublicEventsMock.mockReset();
  });

  afterEach(cleanup);

  it('renders upcoming public events with venue, type, dress code, and description', async () => {
    getPublicEventsMock.mockResolvedValue([
      {
        event_code: 'EVT-101',
        title: 'Rooftop Jazz Night',
        event_type: 'live_music',
        venue_name: 'Sky Lounge',
        venue_location: 'Level 12',
        start_at: '2026-12-24T19:00:00Z',
        end_at: '2026-12-24T22:00:00Z',
        dress_code: 'Smart Casual',
        public_description: 'Complimentary welcome drink for in-house guests.',
      },
    ]);

    render(<UpcomingEventsCard />);

    expect(await screen.findByText('Rooftop Jazz Night')).toBeTruthy();
    expect(screen.getByText('Live music')).toBeTruthy();
    expect(screen.getByText('Sky Lounge (Level 12)')).toBeTruthy();
    expect(screen.getByText('Dress code: Smart Casual')).toBeTruthy();
    expect(screen.getByText('Complimentary welcome drink for in-house guests.')).toBeTruthy();
  });

  it('hides cleanly when there are no public events', async () => {
    getPublicEventsMock.mockResolvedValue([]);

    const { container } = render(<UpcomingEventsCard />);

    await waitFor(() => expect(getPublicEventsMock).toHaveBeenCalledTimes(1));
    expect(container.firstChild).toBeNull();
  });
});
