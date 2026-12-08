import { describe, expect, it } from 'vitest';
import fc from 'fast-check';
import { validateBookingDates } from './bookingUtils';
import { toNumber } from './currency';

const DAY_MS = 24 * 60 * 60 * 1000;

const validYmdArb = fc
  .integer({ min: 0, max: 3650 })
  .map((offsetDays) => {
    const ms = Date.UTC(2024, 0, 1) + offsetDays * DAY_MS;
    const d = new Date(ms);
    const y = d.getUTCFullYear();
    const m = String(d.getUTCMonth() + 1).padStart(2, '0');
    const day = String(d.getUTCDate()).padStart(2, '0');
    return {
      ymd: `${y}-${m}-${day}`,
      epochDays: Math.floor(ms / DAY_MS),
    };
  });

describe('bookingUtils & currency (property-based)', () => {
  it('validateBookingDates accepts iff 0 <= nights <= 30 on valid calendar pairs', () => {
    fc.assert(
      fc.property(validYmdArb, validYmdArb, (ci, co) => {
        const diff = co.epochDays - ci.epochDays;
        const result = validateBookingDates(ci.ymd, co.ymd);
        expect(result.isValid).toBe(diff >= 0 && diff <= 30);
      }),
      { numRuns: 100 },
    );
  });

  it('validateBookingDates rejects impossible calendar dates', () => {
    for (const bad of ['2026-02-29', '2026-02-30', '2026-04-31', '2026-13-01', 'not-a-date']) {
      expect(validateBookingDates(bad, '2026-05-01').isValid).toBe(false);
      expect(validateBookingDates('2026-05-01', bad).isValid).toBe(false);
    }
  });

  it('toNumber never returns NaN for arbitrary numbers, strings, or nullish inputs', () => {
    fc.assert(
      fc.property(
        fc.oneof(
          fc.double({ noDefaultInfinity: false, noNaN: false }),
          fc.string(),
          fc.constant(null),
          fc.constant(undefined),
        ),
        (raw) => {
          const out = toNumber(raw);
          expect(Number.isNaN(out)).toBe(false);
        },
      ),
      { numRuns: 100 },
    );
  });
});
