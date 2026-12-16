import { describe, expect, it } from 'vitest';
import { canAccessNavigationRoute, navigationRouteDefinitions } from './routeRegistry';
import { NAV_GROUP_ORDER } from './navGroups';
import { accessFor } from './routeAccess';

describe('navigation registry integrity', () => {
  it('every nav item has an icon, a label source, and a known group', () => {
    for (const r of navigationRouteDefinitions) {
      expect(r.icon, `${r.id} icon`).toBeTruthy();
      expect(r.navLabel || r.breadcrumbLabel, `${r.id} label`).toBeTruthy();
      expect(NAV_GROUP_ORDER).toContain(r.navGroup);
    }
  });

  it('dashboard is the overview item and is visible to all staff', () => {
    const dash = navigationRouteDefinitions.find((r) => r.id === 'dashboard');
    expect(dash).toBeTruthy();
    expect(dash?.navGroup).toBe('overview');
    expect(dash?.accessControlled).toBe(false);
  });

  it('guards the 6 new PMS operational hubs with canonical seed.sql permissions', () => {
    const ids = ['services', 'shifts', 'lost-and-found', 'concierge', 'waitlist', 'allotments'];
    const routes = ids.map((id) => navigationRouteDefinitions.find((r) => r.id === id)!);
    expect(routes.every(Boolean)).toBe(true);

    const housekeepingAccess = accessFor(['housekeeping:read', 'rooms:read'], ['housekeeping']);
    const receptionistAccess = accessFor(['bookings:read', 'payments:read'], ['receptionist']);
    const guestAccess = accessFor(['bookings:read', 'housekeeping:read'], ['guest']);
    const emptyAccess = accessFor([], ['staff']);

    const check = (id: string, acc: ReturnType<typeof accessFor>) =>
      canAccessNavigationRoute(routes.find((r) => r.id === id)!, {
        ...acc,
        getRoutePolicy: () => undefined,
      });

    expect(check('lost-and-found', housekeepingAccess)).toBe(true);
    expect(check('concierge', housekeepingAccess)).toBe(true);
    expect(check('waitlist', housekeepingAccess)).toBe(false);
    expect(check('services', housekeepingAccess)).toBe(false);
    expect(check('allotments', housekeepingAccess)).toBe(false);
    expect(check('shifts', housekeepingAccess)).toBe(false);

    for (const id of ids) {
      expect(check(id, receptionistAccess)).toBe(true);
      expect(check(id, guestAccess)).toBe(false);
      expect(check(id, emptyAccess)).toBe(false);
    }
  });

  it('places utilities in administration (maintenance:read) and events in front_office (bookings:read)', () => {
    const utilitiesRoute = navigationRouteDefinitions.find((r) => r.id === 'utilities');
    const eventsRoute = navigationRouteDefinitions.find((r) => r.id === 'events');
    expect(utilitiesRoute?.navGroup).toBe('administration');
    expect(eventsRoute?.navGroup).toBe('front_office');

    const check = (route: typeof utilitiesRoute, acc: ReturnType<typeof accessFor>) =>
      canAccessNavigationRoute(route!, {
        ...acc,
        getRoutePolicy: () => undefined,
      });

    const maintenanceRead = accessFor(['maintenance:read'], ['staff']);
    const bookingsRead = accessFor(['bookings:read'], ['receptionist']);
    const guestAccess = accessFor(['maintenance:read', 'bookings:read'], ['guest']);
    const emptyAccess = accessFor([], ['staff']);

    expect(check(utilitiesRoute, maintenanceRead)).toBe(true);
    expect(check(utilitiesRoute, bookingsRead)).toBe(false);
    expect(check(utilitiesRoute, guestAccess)).toBe(false);
    expect(check(utilitiesRoute, emptyAccess)).toBe(false);

    expect(check(eventsRoute, bookingsRead)).toBe(true);
    expect(check(eventsRoute, maintenanceRead)).toBe(false);
    expect(check(eventsRoute, guestAccess)).toBe(false);
    expect(check(eventsRoute, emptyAccess)).toBe(false);
  });
});
