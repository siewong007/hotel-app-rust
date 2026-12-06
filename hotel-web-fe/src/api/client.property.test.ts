import { describe, expect, it } from 'vitest';
import fc from 'fast-check';
import { readErrorData } from './client';
import { buildKyHttpError } from './testSupport/httpError';

describe('API readErrorData consumed-stream fidelity (property-based)', () => {
  it('extracts arbitrary JSON object error bodies even when Response stream is already consumed', () => {
    fc.assert(
      fc.property(
        fc.integer({ min: 400, max: 599 }),
        fc.dictionary(
          fc.string({ minLength: 1, maxLength: 16 }),
          fc.oneof(fc.string({ maxLength: 64 }), fc.integer(), fc.boolean()),
          { minKeys: 1, maxKeys: 6 },
        ),
        (status, body) => {
          const err = buildKyHttpError(status, body);
          expect(err.response.bodyUsed).toBe(true);
          expect(readErrorData(err)).toEqual(body);
        },
      ),
      { numRuns: 100 },
    );
  });

  it('returns an empty object for non-object error bodies', () => {
    fc.assert(
      fc.property(
        fc.oneof(
          fc.string(),
          fc.integer(),
          fc.array(fc.string()),
          fc.constant(null),
          fc.constant(undefined),
        ),
        (nonObjectBody) => {
          const err = buildKyHttpError(500, nonObjectBody);
          expect(readErrorData(err)).toEqual({});
        },
      ),
      { numRuns: 64 },
    );
  });
});
