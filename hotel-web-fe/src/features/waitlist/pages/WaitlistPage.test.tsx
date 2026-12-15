// @vitest-environment jsdom
import { cleanup, fireEvent, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { expectNoAxeViolations } from '../../../test/axe';
import { renderPage } from '../../../test/renderPage';

const mocks = vi.hoisted(() => ({
  listEntries: vi.fn(),
  getMatches: vi.fn(),
  notifyEntry: vi.fn(),
  convertEntry: vi.fn(),
  getRoomTypes: vi.fn(),
}));

vi.mock('../../../api/waitlist.service', () => ({
  WaitlistService: {
    listEntries: mocks.listEntries,
    getMatches: mocks.getMatches,
    createEntry: vi.fn(),
    updateEntry: vi.fn(),
    deleteEntry: vi.fn(),
    notifyEntry: mocks.notifyEntry,
    convertEntry: mocks.convertEntry,
  },
}));

vi.mock('../../../api/rooms.service', () => ({
  RoomsService: {
    getRoomTypes: mocks.getRoomTypes,
  },
}));

import WaitlistPage from './WaitlistPage';

const ENTRY = {
  id: 3,
  guest_id: null,
  guest_name: 'Mei Ling',
  guest_email: 'mei@example.com',
  guest_phone: '+60123456789',
  room_type_id: 2,
  room_type_name: 'Deluxe King',
  room_type_code: 'DLXK',
  check_in_date: '2026-12-20',
  check_out_date: '2026-12-22',
  adults: 2,
  children: 0,
  max_rate: '300.00',
  priority: 5,
  status: 'waiting',
  notes: 'High floor preferred',
  converted_booking_id: null,
  notified_at: null,
  created_by: 1,
  created_at: '2026-12-16T01:00:00Z',
  updated_at: '2026-12-16T01:00:00Z',
};

describe('WaitlistPage', () => {
  beforeEach(() => {
    mocks.getRoomTypes.mockResolvedValue([{ id: 2, name: 'Deluxe King', code: 'DLXK' }]);
    mocks.listEntries.mockResolvedValue([ENTRY]);
    mocks.getMatches.mockResolvedValue([{ ...ENTRY, available_rooms: 2 }]);
    mocks.notifyEntry.mockResolvedValue({ ...ENTRY, status: 'notified' });
    mocks.convertEntry.mockResolvedValue({ ...ENTRY, status: 'converted' });
  });

  afterEach(() => {
    cleanup();
    vi.clearAllMocks();
  });

  it('renders live availability matches banner and entries and passes axe scan', async () => {
    const { container } = renderPage(<WaitlistPage />);
    expect(await screen.findByTestId('waitlist-matches-banner')).toBeTruthy();
    expect(screen.getAllByText(/Mei Ling/).length).toBeGreaterThan(0);
    await expectNoAxeViolations(container);
  });

  it('notifies a matched waitlist entry', async () => {
    renderPage(<WaitlistPage />);
    await screen.findByTestId('waitlist-matches-banner');

    fireEvent.click(screen.getAllByRole('button', { name: 'Notify' })[0]);
    expect(await screen.findByText('Mark guest notified')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Confirm' }));

    await waitFor(() => {
      expect(mocks.notifyEntry).toHaveBeenCalledWith(3, { notes: null });
    });
  });
});
