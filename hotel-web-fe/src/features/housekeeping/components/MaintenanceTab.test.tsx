import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MaintenanceTicket } from '../../../types/maintenance.types';
import { expectNoCriticalAxeViolations } from '../../../test/axe';

const mocks = vi.hoisted(() => ({
  tickets: {
    data: undefined as { items: MaintenanceTicket[]; total: number } | undefined,
    isLoading: false,
    error: null as unknown,
    refetch: vi.fn(),
  },
}));

vi.mock('../hooks/useMaintenanceQueries', () => ({
  useMaintenanceTickets: () => mocks.tickets,
  useCreateMaintenanceTicket: () => ({ mutateAsync: vi.fn(), isPending: false }),
  useUpdateMaintenanceTicket: () => ({ mutateAsync: vi.fn(), isPending: false }),
}));

vi.mock('./NewTicketDialog', () => ({
  default: () => null,
}));

vi.mock('./TicketDetailDialog', () => ({
  default: ({ open, ticket }: { open: boolean; ticket: MaintenanceTicket | null }) =>
    open && ticket ? <div role="dialog">Ticket detail: {ticket.ticket_number}</div> : null,
}));

import MaintenanceTab from './MaintenanceTab';

const sampleTicket = (overrides: Partial<MaintenanceTicket> = {}): MaintenanceTicket =>
  ({
    id: 88,
    ticket_number: 'MNT-088',
    title: 'AC unit rattling',
    description: null,
    room_id: 12,
    room_number: '405',
    category: 'hvac',
    priority: 'critical',
    status: 'open',
    assigned_to: null,
    assigned_to_name: 'Farid',
    created_at: '2026-12-05T02:00:00Z',
    updated_at: '2026-12-05T03:00:00Z',
    ...overrides,
  }) as MaintenanceTicket;

describe('MaintenanceTab', () => {
  beforeEach(() => {
    mocks.tickets = {
      data: { items: [sampleTicket()], total: 1 },
      isLoading: false,
      error: null,
      refetch: vi.fn(),
    };
  });

  afterEach(cleanup);

  it('renders maintenance tickets in DataTable and opens detail dialog on row click', async () => {
    const { container } = render(<MaintenanceTab canWrite onNotify={vi.fn()} />);

    expect(screen.getByRole('table', { name: /maintenance tickets/i })).toBeTruthy();
    expect(screen.getByText('AC unit rattling')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: /MNT-088/i }));
    expect(await screen.findByText('Ticket detail: MNT-088')).toBeTruthy();

    await expectNoCriticalAxeViolations(container);
  });

  it('renders empty state when no tickets match the filter', () => {
    mocks.tickets.data = { items: [], total: 0 };
    render(<MaintenanceTab canWrite={false} onNotify={vi.fn()} />);

    expect(screen.getByText('No maintenance tickets')).toBeTruthy();
  });
});
