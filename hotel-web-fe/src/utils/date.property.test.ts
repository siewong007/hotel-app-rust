import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import fc from 'fast-check';
import {
  addLocalDays,
  formatLocalDate,
  toHotelDateString,
  toHotelInstantIso,
} from './date';

function createLocalStorageStub() {
  const store = new Map<string, string>();
  return {
    getItem: (key: string) => store.get(key) ?? null,
    setItem: (key: string, value: string) => {
      store.set(key, value);
    },
    removeItem: (key: string) => {
      store.delete(key);
    },
    clear: () => {
      store.clear();
    },
  };
}

const HOTEL_TIMEZONES = [
  'Pacific/Pago_Pago',
  'America/Los_Angeles',
  'America/New_York',
  'UTC',
  'Europe/London',
  'Asia/Kuala_Lumpur',
  'Asia/Tokyo',
  'Pacific/Auckland',
  'Pacific/Kiritimati',
] as const;

const ymdArbitrary = fc
  .date({ min: new Date('1970-01-01T00:00:00Z'), max: new Date('2099-12-31T00:00:00Z') })
  .filter((d) => !Number.isNaN(d.getTime()))
  .map((d) => {
    const y = d.getUTCFullYear();
    const m = String(d.getUTCMonth() + 1).padStart(2, '0');
    const day = String(d.getUTCDate()).padStart(2, '0');
    return `${y}-${m}-${day}`;
  });

describe('date utilities (property-based)', () => {
  beforeEach(() => {
    vi.stubGlobal('localStorage', createLocalStorageStub());
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('round-trips every calendar date through toHotelInstantIso across UTC-12..UTC+14 zones', () => {
    fc.assert(
      fc.property(
        ymdArbitrary,
        fc.constantFrom(...HOTEL_TIMEZONES),
        fc.integer({ min: 0, max: 23 }),
        fc.integer({ min: 0, max: 59 }),
        (ymd, tz, hour, minute) => {
          localStorage.setItem('hotelSettings', JSON.stringify({ timezone: tz }));
          const iso = toHotelInstantIso(ymd, hour, minute);
          expect(iso).not.toBeNull();
          expect(toHotelDateString(iso)).toBe(ymd);
        },
      ),
      { numRuns: 100 },
    );
  });

  it('addLocalDays obeys the group inverse law add(add(d, k), -k) === d', () => {
    fc.assert(
      fc.property(
        ymdArbitrary,
        fc.integer({ min: -400, max: 400 }),
        (ymd, delta) => {
          const forward = formatLocalDate(addLocalDays(ymd, delta));
          const roundTrip = formatLocalDate(addLocalDays(forward, -delta));
          expect(roundTrip).toBe(ymd);
        },
      ),
      { numRuns: 100 },
    );
  });
});
