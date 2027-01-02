// @vitest-environment jsdom
import type { ReactNode } from 'react';
import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

const listHandovers = vi.hoisted(() => vi.fn());

vi.mock('../../../api/shifts.service', () => ({
  ShiftsService: { listHandovers },
}));

vi.mock('../../../router', () => ({
  Link: ({ children, to }: { children: ReactNode; to: string }) => <a href={to}>{children}</a>,
}));

import { PinnedHandoversStrip } from './PinnedHandoversStrip';

describe('PinnedHandoversStrip', () => {
  afterEach(() => {
    cleanup();
    listHandovers.mockReset();
  });

  it('renders active pinned handover notes and links to /shifts', async () => {
    listHandovers.mockResolvedValue({
      items: [
        {
          id: 1,
          shift_date: '2026-12-16',
          shift_name: 'morning',
          category: 'vip',
          priority: 'high',
          title: 'VIP late arrival',
          body: 'Hold room 501 until 22:00',
          room_number: '501',
          status: 'open',
          is_pinned: true,
        },
        {
          id: 2,
          shift_date: '2026-12-16',
          shift_name: 'night',
          category: 'general',
          priority: 'normal',
          title: 'Already resolved note',
          body: 'Should not show',
          room_number: null,
          status: 'resolved',
          is_pinned: true,
        },
      ],
      total: 2,
      page: 1,
      page_size: 5,
    });

    render(<PinnedHandoversStrip />);

    expect(await screen.findByText('VIP late arrival')).toBeTruthy();
    expect(screen.queryByText('Already resolved note')).toBeNull();
    const links = screen.getAllByRole('link');
    expect(links.every((link) => link.getAttribute('href') === '/shifts')).toBe(true);
  });

  it('shows empty state when no active pinned notes exist', async () => {
    listHandovers.mockResolvedValue({ items: [], total: 0, page: 1, page_size: 5 });

    render(<PinnedHandoversStrip />);

    expect(await screen.findByText('No pinned handover notes right now.')).toBeTruthy();
  });
});
