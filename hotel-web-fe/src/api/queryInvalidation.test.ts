import { describe, expect, it, vi } from 'vitest';
import { QueryClient } from '@tanstack/react-query';

import { domainForApiPath, invalidateDomain } from './queryInvalidation';
import { queryKeys } from './queryKeys';

// The backend's `publish_data_changes` middleware maps request paths to the
// same domain strings — these cases pin the client side of that contract.
describe('domainForApiPath', () => {
  it('maps booking-side mutations to the bookings domain', () => {
    expect(domainForApiPath('/api/bookings/5/check-in')).toBe('bookings');
    expect(domainForApiPath('/api/payments/refund-deposit/3')).toBe('bookings');
    expect(domainForApiPath('/api/invoices/9/send')).toBe('bookings');
    expect(domainForApiPath('/api/services')).toBe('bookings');
    expect(domainForApiPath('/api/shifts/handovers')).toBe('bookings');
    expect(domainForApiPath('/api/concierge/requests')).toBe('bookings');
    expect(domainForApiPath('/api/waitlist/4')).toBe('bookings');
  });

  it('maps guest, room, ledger, housekeeping, maintenance, and night-audit paths', () => {
    expect(domainForApiPath('/api/guests/12')).toBe('guests');
    expect(domainForApiPath('/api/rooms/4/status')).toBe('rooms');
    expect(domainForApiPath('/api/room-types/2')).toBe('rooms');
    expect(domainForApiPath('/api/room-type-prices/2')).toBe('rooms');
    expect(domainForApiPath('/api/rates/1')).toBe('rooms');
    expect(domainForApiPath('/api/allotments/2')).toBe('rooms');
    expect(domainForApiPath('/api/ical/feeds')).toBe('rooms');
    expect(domainForApiPath('/api/ledgers/7/payments')).toBe('ledgers');
    expect(domainForApiPath('/api/companies/3')).toBe('ledgers');
    expect(domainForApiPath('/api/housekeeping/tasks/1')).toBe('housekeeping');
    expect(domainForApiPath('/api/lost-and-found/1')).toBe('housekeeping');
    expect(domainForApiPath('/api/maintenance/tickets/1')).toBe('maintenance');
    expect(domainForApiPath('/api/utilities/meters/1/readings')).toBe('utilities');
    expect(domainForApiPath('/api/utilities/bills')).toBe('utilities');
    expect(domainForApiPath('/api/events/4/line-items')).toBe('events');
    expect(domainForApiPath('/api/events/venues')).toBe('events');
    expect(domainForApiPath('/api/night-audit/run')).toBe('night-audit');
  });

  it('maps settings mutations to the settings domain', () => {
    expect(domainForApiPath('/api/settings/seasonal_theme')).toBe('settings');
  });

  it('returns null for paths without a staff data domain', () => {
    expect(domainForApiPath('/api/auth/login')).toBeNull();
    expect(domainForApiPath('/api/guest-portal/bookings/1')).toBeNull();
    expect(domainForApiPath('/api/updates/socket')).toBeNull();
  });
});

describe('invalidateDomain', () => {
  it('fans a payments mutation out to bookings, ledgers, and invoices', () => {
    const queryClient = new QueryClient();
    const spy = vi.spyOn(queryClient, 'invalidateQueries');
    invalidateDomain(queryClient, domainForApiPath('/api/payments/1/refund')!);
    const invalidated = spy.mock.calls.map((call) => call[0]?.queryKey?.[0]);
    expect(invalidated).toContain(queryKeys.bookings.all[0]);
    expect(invalidated).toContain(queryKeys.ledgers.all[0]);
    expect(invalidated).toContain(queryKeys.invoices.all[0]);
  });

  it('keeps the ledgers domain on ledger-adjacent keys', () => {
    const queryClient = new QueryClient();
    const spy = vi.spyOn(queryClient, 'invalidateQueries');
    invalidateDomain(queryClient, 'ledgers');
    const invalidated = spy.mock.calls.map((call) => call[0]?.queryKey?.[0]);
    expect(invalidated).toContain(queryKeys.ledgers.all[0]);
    expect(invalidated).toContain(queryKeys.companies.all[0]);
    expect(invalidated).toContain(queryKeys.bookings.all[0]);
    expect(invalidated).not.toContain(queryKeys.guests.all[0]);
  });

  it('invalidates utilities and staff notifications for the utilities domain', () => {
    const queryClient = new QueryClient();
    const spy = vi.spyOn(queryClient, 'invalidateQueries');
    invalidateDomain(queryClient, 'utilities');
    const invalidated = spy.mock.calls.map((call) => call[0]?.queryKey?.[0]);
    expect(invalidated).toContain(queryKeys.utilities.all[0]);
    expect(invalidated).toContain(queryKeys.system.staffNotifications()[0]);
  });

  it('invalidates events and ledgers for the events domain', () => {
    const queryClient = new QueryClient();
    const spy = vi.spyOn(queryClient, 'invalidateQueries');
    invalidateDomain(queryClient, 'events');
    const invalidated = spy.mock.calls.map((call) => call[0]?.queryKey?.[0]);
    expect(invalidated).toContain(queryKeys.events.all[0]);
    expect(invalidated).toContain(queryKeys.ledgers.all[0]);
  });

  it('deduplicates synchronous burst invalidations per QueryClient while keeping clients isolated and allowing subsequent microtasks', async () => {
    const clientA = new QueryClient();
    const clientB = new QueryClient();
    const spyA = vi.spyOn(clientA, 'invalidateQueries');
    const spyB = vi.spyOn(clientB, 'invalidateQueries');

    invalidateDomain(clientA, 'bookings');
    const countAfterFirst = spyA.mock.calls.length;
    invalidateDomain(clientA, 'bookings');
    expect(spyA.mock.calls.length).toBe(countAfterFirst);

    invalidateDomain(clientB, 'bookings');
    expect(spyB.mock.calls.length).toBe(countAfterFirst);

    await Promise.resolve();
    invalidateDomain(clientA, 'bookings');
    expect(spyA.mock.calls.length).toBe(countAfterFirst * 2);
  });
});
