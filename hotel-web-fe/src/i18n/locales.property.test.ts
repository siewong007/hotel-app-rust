import { describe, expect, it } from 'vitest';
import fc from 'fast-check';
import { LOCALE_CODES, matchLocale, negotiateLocale } from './locales';

const SUPPORTED_SET = new Set<string>(LOCALE_CODES);

describe('i18n locale negotiation (property-based)', () => {
  it('negotiateLocale always returns a supported locale without throwing', () => {
    fc.assert(
      fc.property(
        fc.array(
          fc.oneof(
            fc.string({ maxLength: 32 }),
            fc.constantFrom('en-US', 'ms-MY', 'zh-CN', 'zh-TW', 'zh-Hant-CN', 'zh-Hans-TW', 'fr-FR'),
            fc.constant(null),
            fc.constant(undefined),
          ),
          { maxLength: 8 },
        ),
        (candidates) => {
          const chosen = negotiateLocale(candidates);
          expect(SUPPORTED_SET.has(chosen)).toBe(true);
        },
      ),
      { numRuns: 100 },
    );
  });

  it('maps Traditional and Simplified Chinese script subtags deterministically', () => {
    fc.assert(
      fc.property(fc.constantFrom('CN', 'TW', 'HK', 'MO', 'SG', 'MY'), (region) => {
        expect(matchLocale(`zh-Hant-${region}`)).toBe('zh-TW');
        expect(matchLocale(`zh-Hans-${region}`)).toBe('zh');
      }),
      { numRuns: 24 },
    );
  });
});
