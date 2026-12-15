// @vitest-environment jsdom
import { cleanup, fireEvent, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { expectNoAxeViolations } from '../../../test/axe';
import { renderPage } from '../../../test/renderPage';

const mocks = vi.hoisted(() => ({
  listItems: vi.fn(),
  getSummary: vi.fn(),
  createItem: vi.fn(),
  claimItem: vi.fn(),
  shipItem: vi.fn(),
  disposeItem: vi.fn(),
}));

vi.mock('../../../api/lostAndFound.service', () => ({
  LostAndFoundService: {
    listItems: mocks.listItems,
    getSummary: mocks.getSummary,
    createItem: mocks.createItem,
    updateItem: vi.fn(),
    claimItem: mocks.claimItem,
    shipItem: mocks.shipItem,
    disposeItem: mocks.disposeItem,
    deleteItem: vi.fn(),
  },
}));

import LostAndFoundPage from './LostAndFoundPage';

const ITEM = {
  id: 1,
  item_code: 'LF-001',
  title: 'AirPods Pro Case',
  category: 'electronics',
  description: 'White charging case',
  found_location: 'Room 305',
  room_id: 305,
  room_number: '305',
  booking_id: 44,
  booking_number: 'BK-44',
  guest_id: 9,
  guest_name: 'Amir Hakim',
  found_date: '2026-12-15',
  found_by_name: 'Siti',
  storage_location: 'Front Desk Safe',
  status: 'stored',
  claimed_by_name: null,
  claimed_id_number: null,
  claimed_at: null,
  shipping_tracking: null,
  disposal_notes: null,
  disposed_at: null,
  photo_url: null,
  notes: null,
  created_by: 1,
  updated_by: null,
  created_at: '2026-12-15T10:00:00Z',
  updated_at: '2026-12-15T10:00:00Z',
};

describe('LostAndFoundPage', () => {
  beforeEach(() => {
    mocks.getSummary.mockResolvedValue({
      total: 1,
      stored: 1,
      matched: 0,
      claimed: 0,
      shipped: 0,
      disposed: 0,
      active_unclaimed: 1,
      older_than_30_days: 0,
    });
    mocks.listItems.mockResolvedValue({ items: [ITEM], total: 1, page: 1, page_size: 100 });
    mocks.claimItem.mockResolvedValue({ ...ITEM, status: 'claimed', claimed_by_name: 'Amir Hakim' });
  });

  afterEach(() => {
    cleanup();
    vi.clearAllMocks();
  });

  it('renders lost & found KPIs and items and passes axe scan', async () => {
    const { container } = renderPage(<LostAndFoundPage />);
    expect(await screen.findByText('AirPods Pro Case')).toBeTruthy();
    expect(screen.getByText('LF-001')).toBeTruthy();
    await expectNoAxeViolations(container);
  });

  it('claims an item via the claim dialog', async () => {
    renderPage(<LostAndFoundPage />);
    await screen.findByText('AirPods Pro Case');

    fireEvent.click(screen.getByRole('button', { name: 'Claim' }));
    expect(await screen.findByText('Record item claim')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Confirm' }));

    await waitFor(() => {
      expect(mocks.claimItem).toHaveBeenCalledWith(1, expect.objectContaining({ claimed_by_name: 'Amir Hakim' }));
    });
  });
});
