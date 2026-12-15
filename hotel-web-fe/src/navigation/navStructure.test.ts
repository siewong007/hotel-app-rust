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
});
