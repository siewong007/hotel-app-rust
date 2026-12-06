/**
 * Font selection and binary byte loading for the WASM (`krilla`) PDF worker.
 *
 * `krilla` subsets embedded fonts per document to only the used glyphs, keeping
 * exported PDFs a few tens of kilobytes instead of embedding the entire ~19 MB
 * CJK font. Latin locales load the lightweight subset Inter TTFs (~46 KiB each),
 * while Chinese locales (`zh`, `zh-TW`) lazily fetch Noto Sans CJK SC once and
 * cache the parsed font inside the WASM worker without base64 encoding.
 */

import { DEFAULT_LOCALE, type LocaleCode } from '../i18n/locales';
import cjkFontUrl from '../assets/fonts/NotoSansCJKsc-Regular.ttf?url';
import latinRegularUrl from '../assets/fonts/Inter-Regular.ttf?url';
import latinBoldUrl from '../assets/fonts/Inter-Bold.ttf?url';

export const PDF_CJK_FONT = 'NotoSansCJKsc';
export const PDF_LATIN_FONT = 'Inter';

export interface PdfFontBundle {
  regularKey: string;
  regularBytes: Uint8Array;
  boldKey?: string;
  boldBytes?: Uint8Array;
}

/** Locales whose text the compact Latin fonts cannot render. */
export const localeNeedsCjkFont = (locale: LocaleCode): boolean =>
  locale === 'zh' || locale === 'zh-TW';

export const getPdfFontKeys = (
  locale: LocaleCode = DEFAULT_LOCALE,
): { regularKey: string; boldKey?: string } =>
  localeNeedsCjkFont(locale)
    ? { regularKey: PDF_CJK_FONT }
    : { regularKey: `${PDF_LATIN_FONT}-Regular`, boldKey: `${PDF_LATIN_FONT}-Bold` };

const fontBytesCache = new Map<string, Promise<Uint8Array>>();

const fetchFontBytes = (assetUrl: string): Promise<Uint8Array> => {
  // Resolve relative to baseURI so custom protocols (Tauri, jsdom) work cleanly.
  const base = typeof self !== 'undefined' && self.location ? self.location.href : 'http://localhost/';
  const resolved = new URL(assetUrl, base).href;
  const cached = fontBytesCache.get(resolved);
  if (cached) return cached;

  const pending = fetch(resolved)
    .then((response) => {
      if (!response.ok) throw new Error(`Font fetch failed: ${response.status}`);
      return response.arrayBuffer();
    })
    .then((buf) => new Uint8Array(buf))
    .catch((error) => {
      // A failed fetch must not poison the cache — the next export retries.
      fontBytesCache.delete(resolved);
      throw error;
    });

  fontBytesCache.set(resolved, pending);
  return pending;
};

/** Test hook — clears memoized font binary downloads between cases. */
export const resetPdfFontCacheForTests = (): void => {
  fontBytesCache.clear();
};

/**
 * Fetches and caches the raw TrueType bytes needed for `locale`.
 */
export const loadPdfFontsForLocale = async (
  locale: LocaleCode = DEFAULT_LOCALE,
): Promise<PdfFontBundle> => {
  if (localeNeedsCjkFont(locale)) {
    const regularBytes = await fetchFontBytes(cjkFontUrl);
    return {
      regularKey: PDF_CJK_FONT,
      regularBytes,
    };
  }

  const [regularBytes, boldBytes] = await Promise.all([
    fetchFontBytes(latinRegularUrl),
    fetchFontBytes(latinBoldUrl),
  ]);
  return {
    regularKey: `${PDF_LATIN_FONT}-Regular`,
    regularBytes,
    boldKey: `${PDF_LATIN_FONT}-Bold`,
    boldBytes,
  };
};
