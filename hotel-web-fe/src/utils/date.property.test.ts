import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import fc from 'fast-check';
import {
  addLocalDays,
  formatLocalDate,
  hotelMinutesOfDay,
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
  it('keeps 23:00 on 2073-04-01 in Pacific/Auckland before the DST change', () => {
    localStorage.setItem('hotelSettings', JSON.stringify({ timezone: 'Pacific/Auckland' }));
    const iso = toHotelInstantIso('2073-04-01', 23, 0);
    expect(iso).toBe('2073-04-01T10:00:00.000Z');
    expect(toHotelDateString(iso)).toBe('2073-04-01');
    expect(hotelMinutesOfDay(new Date(iso!))).toBe(23 * 60);
  });

  it.each([
    ['America/New_York', '2026-03-08', 3, 30, '2026-03-08T07:30:00.000Z'],
    ['America/New_York', '2026-03-08', 2, 30, '2026-03-08T07:30:00.000Z'],
    ['Europe/London', '2026-03-29', 1, 30, '2026-03-29T01:30:00.000Z'],
    ['America/New_York', '2026-11-01', 0, 30, '2026-11-01T04:30:00.000Z'],
    ['Pacific/Auckland', '2026-09-27', 12, 0, '2026-09-26T23:00:00.000Z'],
    ['Asia/Kuala_Lumpur', '2026-07-26', 12, 30, '2026-07-26T04:30:00.000Z'],
  ])('resolves %s %s %i:%i across offset changes', (timezone, date, hour, minute, expected) => {
    localStorage.setItem('hotelSettings', JSON.stringify({ timezone }));
    expect(toHotelInstantIso(date, hour, minute)).toBe(expected);
  });

});
