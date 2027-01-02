import type { QueryClient, QueryKey } from '@tanstack/react-query';
import { queryKeys } from './queryKeys';

function createClientTabId(): string {
  const randomUuid = globalThis.crypto?.randomUUID?.();
  if (randomUuid) return randomUuid;
  return `tab-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;
}

export const CLIENT_TAB_ID: string = createClientTabId();

const inFlightTickInvalidations = new WeakMap<QueryClient, Set<string>>();

export function resetInvalidationDedupeForTests(client?: QueryClient): void {
  if (client) {
    inFlightTickInvalidations.delete(client);
  }
}

const invalidate = (queryClient: QueryClient, queryKey: QueryKey) => {
  let seen = inFlightTickInvalidations.get(queryClient);
  if (!seen) {
    seen = new Set<string>();
    inFlightTickInvalidations.set(queryClient, seen);
    queueMicrotask(() => {
      inFlightTickInvalidations.delete(queryClient);
    });
  }
  const cacheKey = JSON.stringify(queryKey);
  if (seen.has(cacheKey)) {
    return;
  }
  seen.add(cacheKey);
  void queryClient.invalidateQueries({ queryKey });
};

export function invalidateBookingDependencies(queryClient: QueryClient) {
  invalidate(queryClient, queryKeys.bookings.all);
  invalidate(queryClient, queryKeys.rooms.all);
  invalidate(queryClient, queryKeys.guests.all);
  invalidate(queryClient, queryKeys.nightAudit.all);
  invalidate(queryClient, queryKeys.audit.all);
  invalidate(queryClient, queryKeys.dashboard.all);
  invalidate(queryClient, queryKeys.analytics.all);
  invalidate(queryClient, queryKeys.invoices.all);
  invalidate(queryClient, queryKeys.complimentary.all);
  invalidate(queryClient, queryKeys.ledgers.all);
  invalidate(queryClient, queryKeys.services.all);
  invalidate(queryClient, queryKeys.shifts.all);
  invalidate(queryClient, queryKeys.concierge.all);
  invalidate(queryClient, queryKeys.waitlist.all);
}

export function invalidateGuestDependencies(queryClient: QueryClient) {
  invalidate(queryClient, queryKeys.guests.all);
  invalidate(queryClient, queryKeys.bookings.all);
  invalidate(queryClient, queryKeys.audit.all);
  invalidate(queryClient, queryKeys.dashboard.all);
  invalidate(queryClient, queryKeys.analytics.all);
  invalidate(queryClient, queryKeys.complimentary.all);
  invalidate(queryClient, queryKeys.ledgers.all);
  invalidate(queryClient, queryKeys.services.all);
  invalidate(queryClient, queryKeys.shifts.all);
  invalidate(queryClient, queryKeys.concierge.all);
  invalidate(queryClient, queryKeys.waitlist.all);
}

export function invalidateRoomDependencies(queryClient: QueryClient) {
  invalidate(queryClient, queryKeys.rooms.all);
  invalidate(queryClient, queryKeys.roomTypes.all);
  invalidate(queryClient, queryKeys.bookings.all);
  invalidate(queryClient, queryKeys.nightAudit.all);
  invalidate(queryClient, queryKeys.audit.all);
  invalidate(queryClient, queryKeys.dashboard.all);
  invalidate(queryClient, queryKeys.analytics.all);
  invalidate(queryClient, queryKeys.complimentary.all);
  invalidate(queryClient, queryKeys.allotments.all);
}

export function invalidateLedgerDependencies(queryClient: QueryClient) {
  invalidate(queryClient, queryKeys.ledgers.all);
  invalidate(queryClient, queryKeys.companies.all);
  invalidate(queryClient, queryKeys.bookings.all);
  invalidate(queryClient, queryKeys.invoices.all);
  invalidate(queryClient, queryKeys.audit.all);
  invalidate(queryClient, queryKeys.dashboard.all);
  invalidate(queryClient, queryKeys.analytics.all);
}

export function invalidateNightAuditDependencies(queryClient: QueryClient) {
  invalidate(queryClient, queryKeys.nightAudit.all);
  invalidate(queryClient, queryKeys.bookings.all);
  invalidate(queryClient, queryKeys.rooms.all);
  invalidate(queryClient, queryKeys.audit.all);
  invalidate(queryClient, queryKeys.dashboard.all);
  invalidate(queryClient, queryKeys.analytics.all);
  invalidate(queryClient, queryKeys.invoices.all);
  invalidate(queryClient, queryKeys.complimentary.all);
  invalidate(queryClient, queryKeys.ledgers.all);
  invalidate(queryClient, queryKeys.services.all);
  invalidate(queryClient, queryKeys.shifts.all);
  invalidate(queryClient, queryKeys.concierge.all);
  invalidate(queryClient, queryKeys.waitlist.all);
}

export function invalidatePaymentApprovalDependencies(queryClient: QueryClient) {
  invalidate(queryClient, queryKeys.paymentApprovals.all);
  invalidate(queryClient, queryKeys.bookings.all);
  invalidate(queryClient, queryKeys.audit.all);
  invalidate(queryClient, queryKeys.dashboard.all);
  invalidate(queryClient, queryKeys.analytics.all);
  invalidate(queryClient, queryKeys.invoices.all);
  invalidate(queryClient, queryKeys.ledgers.all);
  invalidate(queryClient, queryKeys.system.staffNotifications());
}

export function invalidateImportedData(queryClient: QueryClient) {
  invalidate(queryClient, queryKeys.bookings.all);
  invalidate(queryClient, queryKeys.guests.all);
  invalidate(queryClient, queryKeys.rooms.all);
  invalidate(queryClient, queryKeys.roomTypes.all);
  invalidate(queryClient, queryKeys.nightAudit.all);
  invalidate(queryClient, queryKeys.audit.all);
  invalidate(queryClient, queryKeys.dashboard.all);
  invalidate(queryClient, queryKeys.analytics.all);
  invalidate(queryClient, queryKeys.invoices.all);
  invalidate(queryClient, queryKeys.complimentary.all);
  invalidate(queryClient, queryKeys.ledgers.all);
  invalidate(queryClient, queryKeys.services.all);
  invalidate(queryClient, queryKeys.shifts.all);
  invalidate(queryClient, queryKeys.concierge.all);
  invalidate(queryClient, queryKeys.waitlist.all);
}

/**
 * Coarse-grained data domains shared by the local auto-invalidation hook and
 * the realtime `data_changed` socket. The backend's `publish_data_changes`
 * middleware maps request paths to the same domain names — keep them in step.
 */
export type ApiDomain =
  | 'bookings'
  | 'guests'
  | 'rooms'
  | 'ledgers'
  | 'housekeeping'
  | 'night-audit'
  | 'notifications'
  | 'payments'
  | 'support'
  | 'ekyc'
  | 'maintenance'
  | 'utilities'
  | 'events'
  | 'settings';

/**
 * Map an API request path to the data domain a successful mutation affects.
 * Only domains whose data these pages display are mapped — auth, guest-portal,
 * settings, profile, and other unmapped paths return `null` (no refresh).
 * `/api/payments` and `/api/invoices` resolve to `bookings` because
 * `invalidateBookingDependencies` already fans out to invoices, ledgers, rooms,
 * and guests.
 */
export function domainForApiPath(path: string): ApiDomain | null {
  const normalized = path.replace(/^\/api/, '').split('?')[0];
  const first = normalized.split('/').filter(Boolean)[0] ?? '';
  switch (first) {
    case 'bookings':
    case 'payments':
    case 'invoices':
    case 'services':
    case 'complimentary':
    case 'shifts':
    case 'concierge':
    case 'waitlist':
      return 'bookings';
    case 'guests':
      return 'guests';
    case 'rooms':
    case 'room-types':
    case 'room-type-prices':
    case 'rates':
    case 'allotments':
    case 'ical':
      return 'rooms';
    case 'ledgers':
    case 'companies':
      return 'ledgers';
    case 'housekeeping':
    case 'lost-and-found':
      return 'housekeeping';
    case 'night-audit':
      return 'night-audit';
    case 'support':
      return 'support';
    case 'ekyc':
      return 'ekyc';
    case 'maintenance':
      return 'maintenance';
    case 'utilities':
      return 'utilities';
    case 'events':
      return 'events';
    case 'settings':
    case 'codes':
    case 'number-sequences':
    case 'tax-schedules':
      return 'settings';
    default:
      return null;
  }
}

export function invalidateDomain(queryClient: QueryClient, domain: ApiDomain) {
  switch (domain) {
    case 'bookings':
      return invalidateBookingDependencies(queryClient);
    case 'guests':
      return invalidateGuestDependencies(queryClient);
    case 'rooms':
      return invalidateRoomDependencies(queryClient);
    case 'ledgers':
      return invalidateLedgerDependencies(queryClient);
    case 'housekeeping':
      invalidate(queryClient, queryKeys.housekeeping.all);
      invalidate(queryClient, queryKeys.lostAndFound.all);
      invalidate(queryClient, queryKeys.system.staffNotifications());
      return;
    case 'night-audit':
      return invalidateNightAuditDependencies(queryClient);
    case 'notifications':
      invalidate(queryClient, queryKeys.system.staffNotifications());
      invalidate(queryClient, queryKeys.system.jobFailures());
      return;
    case 'payments':
      return invalidatePaymentApprovalDependencies(queryClient);
    case 'support':
      invalidate(queryClient, queryKeys.support.all);
      invalidate(queryClient, queryKeys.system.staffNotifications());
      return;
    case 'ekyc':
      invalidate(queryClient, queryKeys.ekyc.all);
      invalidate(queryClient, queryKeys.system.staffNotifications());
      return;
    case 'maintenance':
      invalidate(queryClient, queryKeys.maintenance.all);
      invalidate(queryClient, queryKeys.housekeeping.all);
      invalidate(queryClient, queryKeys.system.staffNotifications());
      return;
    case 'utilities':
      invalidate(queryClient, queryKeys.utilities.all);
      invalidate(queryClient, queryKeys.system.staffNotifications());
      return;
    case 'events':
      invalidate(queryClient, queryKeys.events.all);
      invalidate(queryClient, queryKeys.ledgers.all);
      return;
    case 'settings':
      invalidate(queryClient, queryKeys.settings.all);
      invalidate(queryClient, queryKeys.codes.all);
      invalidate(queryClient, queryKeys.numberSequences.all);
      invalidate(queryClient, queryKeys.taxSchedules.all);
      return;
  }
}
