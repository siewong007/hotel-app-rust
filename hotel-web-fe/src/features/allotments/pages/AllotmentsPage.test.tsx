// @vitest-environment jsdom
import { cleanup, fireEvent, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { expectNoAxeViolations } from '../../../test/axe';
import { renderPage } from '../../../test/renderPage';

const mocks = vi.hoisted(() => ({
  listAllotments: vi.fn(),
  getSummary: vi.fn(),
  pickupAllotment: vi.fn(),
  releaseAllotment: vi.fn(),
  getRoomTypes: vi.fn(),
  getCompanies: vi.fn(),
}));

vi.mock('../../../api/allotments.service', () => ({
  AllotmentsService: {
    listAllotments: mocks.listAllotments,
    getSummary: mocks.getSummary,
    createAllotment: vi.fn(),
    updateAllotment: vi.fn(),
    deleteAllotment: vi.fn(),
    pickupAllotment: mocks.pickupAllotment,
    releaseAllotment: mocks.releaseAllotment,
  },
}));

vi.mock('../../../api/rooms.service', () => ({
  RoomsService: {
    getRoomTypes: mocks.getRoomTypes,
  },
}));

vi.mock('../../../api/companies.service', () => ({
  CompaniesService: {
    getCompanies: mocks.getCompanies,
  },
}));

import AllotmentsPage from './AllotmentsPage';

const ALLOTMENT = {
  id: 7,
  allotment_code: 'CORP-2026',
  name: 'Tech Summit Block',
  company_id: 2,
  company_name: 'Acme Corp',
  room_type_id: 1,
  room_type_name: 'Deluxe King',
  room_type_code: 'DLXK',
  start_date: '2026-12-20',
  end_date: '2026-12-23',
  rooms_blocked: 10,
  rooms_picked_up: 4,
  rooms_remaining: 6,
  cutoff_date: '2026-12-18',
  negotiated_rate: '240.00',
  status: 'active',
  contact_name: 'John Tan',
  contact_email: 'john@acme.com',
  notes: null,
  created_by: 1,
  created_at: '2026-12-10T00:00:00Z',
  updated_at: '2026-12-10T00:00:00Z',
};

describe('AllotmentsPage', () => {
  beforeEach(() => {
    mocks.getRoomTypes.mockResolvedValue([{ id: 1, name: 'Deluxe King', code: 'DLXK' }]);
    mocks.getCompanies.mockResolvedValue([{ id: 2, company_name: 'Acme Corp' }]);
    mocks.getSummary.mockResolvedValue({
      total_allotments: 1,
      active_allotments: 1,
      released_allotments: 0,
      total_rooms_blocked: 10,
      total_rooms_picked_up: 4,
      total_rooms_remaining: 6,
      upcoming_cutoffs: 1,
    });
    mocks.listAllotments.mockResolvedValue([ALLOTMENT]);
    mocks.pickupAllotment.mockResolvedValue({ ...ALLOTMENT, rooms_picked_up: 5, rooms_remaining: 5 });
  });

  afterEach(() => {
    cleanup();
    vi.clearAllMocks();
  });

  it('renders cutoff warning, KPIs, and allotments table and passes axe scan', async () => {
    const { container } = renderPage(<AllotmentsPage />);
    expect(await screen.findByTestId('allotments-cutoff-warning')).toBeTruthy();
    expect(screen.getByText('Tech Summit Block')).toBeTruthy();
    await expectNoAxeViolations(container);
  });

  it('records pickup through pickup dialog', async () => {
    renderPage(<AllotmentsPage />);
    await screen.findByText('Tech Summit Block');

    fireEvent.click(screen.getByRole('button', { name: 'Record pickup' }));
    expect(await screen.findByText('Record room pickup')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Confirm' }));

    await waitFor(() => {
      expect(mocks.pickupAllotment).toHaveBeenCalledWith(7, { delta: 1 });
    });
  });
});
