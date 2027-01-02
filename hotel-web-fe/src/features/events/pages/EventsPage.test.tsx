// @vitest-environment jsdom
import { cleanup, fireEvent, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { APIError } from '../../../api/client';
import { expectNoAxeViolations } from '../../../test/axe';
import { renderPage } from '../../../test/renderPage';

const mocks = vi.hoisted(() => ({
  getSummary: vi.fn(),
  listEvents: vi.fn(),
  getEvent: vi.fn(),
  createEvent: vi.fn(),
  updateEvent: vi.fn(),
  listVenues: vi.fn(),
  listLineItems: vi.fn(),
  createLineItem: vi.fn(),
  listTasks: vi.fn(),
  updateTask: vi.fn(),
  getBeo: vi.fn(),
  postToLedger: vi.fn(),
}));

vi.mock('../../../api/events.service', () => ({
  EventsService: {
    getSummary: mocks.getSummary,
    listEvents: mocks.listEvents,
    getEvent: mocks.getEvent,
    createEvent: mocks.createEvent,
    updateEvent: mocks.updateEvent,
    deleteEvent: vi.fn(),
    listVenues: mocks.listVenues,
    createVenue: vi.fn(),
    updateVenue: vi.fn(),
    deleteVenue: vi.fn(),
    listLineItems: mocks.listLineItems,
    createLineItem: mocks.createLineItem,
    updateLineItem: vi.fn(),
    deleteLineItem: vi.fn(),
    listTasks: mocks.listTasks,
    createTask: vi.fn(),
    updateTask: mocks.updateTask,
    deleteTask: vi.fn(),
    getBeo: mocks.getBeo,
    postToLedger: mocks.postToLedger,
  },
}));

vi.mock('../../../api/companies.service', () => ({
  CompaniesService: { getCompanies: vi.fn().mockResolvedValue([]) },
}));
vi.mock('../../../api/guests.service', () => ({
  GuestsService: { getAllGuests: vi.fn().mockResolvedValue([]) },
}));
vi.mock('../../../api/allotments.service', () => ({
  AllotmentsService: { listAllotments: vi.fn().mockResolvedValue([]) },
}));
vi.mock('../../../api/users.service', () => ({
  UsersService: { getDirectory: vi.fn().mockResolvedValue({ data: [] }) },
}));

import EventsPage from './EventsPage';

const VENUE = {
  id: 2,
  code: 'GRAND-BALL',
  name: 'Grand Ballroom',
  venue_type: 'ballroom',
  floor: '2',
  location: 'East Wing',
  area_sqm: '450',
  capacities_json: { banquet: 300, theater: 500 },
  hourly_rate: '500.00',
  half_day_rate: '1800.00',
  full_day_rate: '3200.00',
  amenities_json: ['Stage', 'Projector'],
  status: 'active',
  notes: null,
  created_by: 1,
  updated_by: 1,
  created_at: '2026-12-01T00:00:00Z',
  updated_at: '2026-12-01T00:00:00Z',
};

const EVENT = {
  id: 10,
  event_code: 'EVT-202612-A1B2',
  title: 'Annual Tech Summit',
  event_type: 'conference',
  venue_id: 2,
  venue_code: 'GRAND-BALL',
  venue_name: 'Grand Ballroom',
  venue_location: 'East Wing',
  start_at: '2026-12-22T09:00:00Z',
  end_at: '2026-12-22T17:00:00Z',
  setup_minutes: 60,
  teardown_minutes: 30,
  expected_attendees: 180,
  guaranteed_attendees: 150,
  setup_style: 'theater',
  status: 'confirmed',
  organizer_name: 'Aisyah Rahman',
  organizer_email: 'aisyah@tech.my',
  organizer_phone: '+60123456789',
  company_id: null,
  company_name: null,
  guest_id: null,
  guest_name: null,
  allotment_id: null,
  allotment_code: null,
  allotment_name: null,
  venue_fee: '3200.00',
  packages_total: '4500.00',
  tax_amount: '462.00',
  total_amount: '8162.00',
  deposit_amount: '2000.00',
  paid_amount: '2000.00',
  currency: 'MYR',
  ledger_id: null as number | null,
  is_public_guest_event: false,
  public_description: null,
  av_notes: '2 wireless mics',
  dietary_notes: 'Halal catering',
  internal_notes: null,
  created_by: 1,
  updated_by: 1,
  created_at: '2026-12-05T00:00:00Z',
  updated_at: '2026-12-05T00:00:00Z',
};

const LINE_ITEM = {
  id: 31,
  event_id: 10,
  category: 'catering',
  description: 'Full-Day Coffee & Lunch',
  quantity: '150',
  unit_price: '30.00',
  tax_amount: '270.00',
  total_price: '4500.00',
  notes: null,
  sort_order: 1,
  created_at: '2026-12-05T00:00:00Z',
  updated_at: '2026-12-05T00:00:00Z',
};

const TASK = {
  id: 41,
  event_id: 10,
  title: 'Test podium microphones',
  department: 'av',
  due_at: '2026-12-22T08:00:00Z',
  assigned_to: null,
  assigned_to_name: null,
  status: 'pending',
  notes: null,
  completed_at: null,
  created_by: 1,
  created_at: '2026-12-05T00:00:00Z',
  updated_at: '2026-12-05T00:00:00Z',
};

describe('EventsPage', () => {
  beforeEach(() => {
    mocks.getSummary.mockResolvedValue({
      total_events: 1,
      inquiry_events: 0,
      tentative_events: 0,
      confirmed_events: 1,
      in_progress_events: 0,
      completed_events: 0,
      cancelled_events: 0,
      upcoming_events: 1,
      total_revenue: '8162.00',
      total_paid: '2000.00',
      total_venues: 1,
      active_venues: 1,
    });
    mocks.listEvents.mockResolvedValue([EVENT]);
    mocks.getEvent.mockResolvedValue(EVENT);
    mocks.listVenues.mockResolvedValue([VENUE]);
    mocks.listLineItems.mockResolvedValue([LINE_ITEM]);
    mocks.listTasks.mockResolvedValue([TASK]);
    mocks.getBeo.mockResolvedValue({
      event: EVENT,
      venue: VENUE,
      organizer: { name: 'Aisyah Rahman', email: 'aisyah@tech.my', phone: '+60123456789' },
      company: null,
      guest: null,
      allotment: null,
      notes: {
        av_notes: '2 wireless mics',
        dietary_notes: 'Halal catering',
        internal_notes: null,
        public_description: null,
      },
      line_items_by_category: [
        {
          category: 'catering',
          items: [LINE_ITEM],
          subtotal: '4500.00',
          tax_total: '270.00',
          total: '4770.00',
        },
      ],
      totals: {
        currency: 'MYR',
        venue_fee: '3200.00',
        packages_total: '4500.00',
        tax_amount: '462.00',
        total_amount: '8162.00',
        deposit_amount: '2000.00',
        paid_amount: '2000.00',
        balance_due: '6162.00',
      },
      tasks: [TASK],
    });
    mocks.updateTask.mockResolvedValue({ ...TASK, status: 'completed' });
    mocks.postToLedger.mockResolvedValue({
      event_id: 10,
      event_code: EVENT.event_code,
      ledger_id: 88,
      invoice_number: 'INV-9001',
      amount: '8162.00',
      currency: 'MYR',
      folio_type: 'city_ledger',
      post_type: 'fnb_banquet',
      expense_type: 'conference',
      department_code: 'FNB',
      reference_number: EVENT.event_code,
      already_posted: false,
    });
  });

  afterEach(() => {
    cleanup();
    vi.clearAllMocks();
  });

  it('renders KPIs, events table, and passes axe accessibility scan', async () => {
    const { container } = renderPage(<EventsPage />, {
      auth: { permissions: ['bookings:read', 'bookings:create', 'bookings:update', 'bookings:manage', 'ledgers:create'] },
    });
    expect(await screen.findByText('Annual Tech Summit')).toBeTruthy();
    await expectNoAxeViolations(container);
  });

  it('shows clear 409 conflict alert when creating an overlapping event', async () => {
    mocks.createEvent.mockRejectedValue(
      new APIError("Venue time slot overlaps with event 'EVT-202612-A1B2' (Annual Tech Summit)", 409),
    );
    renderPage(<EventsPage />, {
      auth: { permissions: ['bookings:read', 'bookings:create'] },
    });
    await screen.findByText('Annual Tech Summit');

    fireEvent.click(screen.getByRole('button', { name: 'New Event' }));
    const titleInput = await screen.findByLabelText(/Event Title/i);
    fireEvent.change(titleInput, { target: { value: 'Overlapping Gala' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));

    expect(await screen.findByTestId('event-conflict-alert')).toBeTruthy();
    expect(screen.getByText(/Venue Schedule Conflict \(409\)/i)).toBeTruthy();
  });

  it('opens Event Detail Drawer for line items, task toggle, BEO preview, and Post to Ledger', async () => {
    renderPage(<EventsPage />, {
      auth: { permissions: ['bookings:read', 'bookings:update', 'ledgers:create'] },
    });
    await screen.findByText('Annual Tech Summit');

    fireEvent.click(screen.getByRole('button', { name: 'View details' }));
    expect(await screen.findByRole('button', { name: 'Post to Ledger' })).toBeTruthy();

    fireEvent.click(screen.getByRole('tab', { name: /Line Items/i }));
    expect(await screen.findByText('Full-Day Coffee & Lunch')).toBeTruthy();

    fireEvent.click(screen.getByRole('tab', { name: /Run-Sheet Tasks/i }));
    expect(await screen.findByText('Test podium microphones')).toBeTruthy();
    fireEvent.click(screen.getByRole('checkbox', { name: 'Mark completed' }));
    await waitFor(() => {
      expect(mocks.updateTask).toHaveBeenCalledWith(10, 41, { status: 'completed' });
    });

    fireEvent.click(screen.getByRole('tab', { name: /BEO Preview/i }));
    expect(await screen.findByTestId('beo-preview-sheet')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Post to Ledger' }));
    const confirmBtns = screen.getAllByRole('button', { name: 'Post to Ledger' });
    fireEvent.click(confirmBtns.at(-1)!);
    await waitFor(() => {
      expect(mocks.postToLedger).toHaveBeenCalledWith(
        10,
        expect.objectContaining({ folio_type: 'city_ledger' }),
      );
    });
  });

  it('gates Post to Ledger on BOTH bookings:update and ledgers:create', async () => {
    renderPage(<EventsPage />, {
      auth: { permissions: ['bookings:read', 'bookings:update'] },
    });
    await screen.findByText('Annual Tech Summit');
    fireEvent.click(screen.getByRole('button', { name: 'View details' }));
    await screen.findByText('EVT-202612-A1B2', { exact: false });
    expect(screen.queryByRole('button', { name: 'Post to Ledger' })).toBeNull();
  });
});
