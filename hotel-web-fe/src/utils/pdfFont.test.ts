import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  getPdfFontKeys,
  loadPdfFontsForLocale,
  localeNeedsCjkFont,
  PDF_CJK_FONT,
  PDF_LATIN_FONT,
  resetPdfFontCacheForTests,
} from './pdfFont';

const mockFontFetch = () =>
  vi
    .spyOn(globalThis, 'fetch')
    .mockImplementation(() => Promise.resolve(new Response(new Uint8Array([1, 2, 3]).buffer, { status: 200 })));

describe('pdfFont', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    resetPdfFontCacheForTests();
  });

  it('marks zh and zh-TW as needing the embedded CJK font', () => {
    expect(localeNeedsCjkFont('zh')).toBe(true);
    expect(localeNeedsCjkFont('zh-TW')).toBe(true);
    expect(localeNeedsCjkFont('en')).toBe(false);
    expect(localeNeedsCjkFont('ms')).toBe(false);
  });

  it('returns compact Inter font keys for Latin locales and caches regular + bold fetches', async () => {
    const fetchSpy = mockFontFetch();

    expect(getPdfFontKeys('en')).toEqual({
      regularKey: `${PDF_LATIN_FONT}-Regular`,
      boldKey: `${PDF_LATIN_FONT}-Bold`,
    });

    const bundle = await loadPdfFontsForLocale('en');
    expect(bundle.regularKey).toBe(`${PDF_LATIN_FONT}-Regular`);
    expect(bundle.boldKey).toBe(`${PDF_LATIN_FONT}-Bold`);
    expect(bundle.regularBytes).toBeInstanceOf(Uint8Array);
    expect(bundle.boldBytes).toBeInstanceOf(Uint8Array);
    expect(fetchSpy).toHaveBeenCalledTimes(2);

    // Subsequent Latin load reuses cached font bytes without fetching again.
    await loadPdfFontsForLocale('ms');
    expect(fetchSpy).toHaveBeenCalledTimes(2);
  });

  it('fetches NotoSansCJKsc binary bytes once for zh and reuses across zh-TW', async () => {
    const fetchSpy = mockFontFetch();

    const bundle = await loadPdfFontsForLocale('zh');
    expect(bundle.regularKey).toBe(PDF_CJK_FONT);
    expect(bundle.boldKey).toBeUndefined();
    expect(bundle.regularBytes).toBeInstanceOf(Uint8Array);
    expect(fetchSpy).toHaveBeenCalledTimes(1);

    await loadPdfFontsForLocale('zh-TW');
    expect(fetchSpy).toHaveBeenCalledTimes(1);
  });

  it('does not cache a failed fetch — the next export retries', async () => {
    const fetchSpy = vi
      .spyOn(globalThis, 'fetch')
      .mockRejectedValueOnce(new Error('offline'))
      .mockImplementation(() => Promise.resolve(new Response(new Uint8Array([1]).buffer, { status: 200 })));

    await expect(loadPdfFontsForLocale('zh')).rejects.toThrow('offline');
    const retried = await loadPdfFontsForLocale('zh');
    expect(retried.regularKey).toBe(PDF_CJK_FONT);
    expect(fetchSpy).toHaveBeenCalledTimes(2);
  });
});
