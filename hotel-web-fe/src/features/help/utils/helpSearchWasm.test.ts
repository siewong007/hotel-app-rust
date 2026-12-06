import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { readWasmBinary } from '../../../test/loadWasm';
import { initErpWasmSync, resetErpWasmForTests } from '../../../wasm/erpWasmRuntime';
import type { HelpArticle } from '../types';
import { searchArticlesFast } from './helpSearchWasm';

const SAMPLE_ARTICLES: HelpArticle[] = [
  {
    slug: 'walkin-checkin',
    title: 'Walk-In Check-In & eKYC Passport Verification',
    summary: 'Verify guest passport or MyKad during hotel arrival.',
    category: 'bookings',
    keywords: ['checkin', 'passport', 'mykad'],
    blocks: [
      { type: 'paragraph', text: 'Assign an inspected room after completing eKYC identity checks.' },
    ],
    relatedSlugs: [],
    lastReviewed: '2026-12-01',
  },
  {
    slug: 'night-audit-close',
    title: 'Night Audit Posting & Ledger Close',
    summary: 'Close daily room revenue, folios, and receivables.',
    category: 'reports-night-audit',
    keywords: ['night audit', 'folio', 'settlement'],
    blocks: [
      { type: 'paragraph', text: 'Reconcile all completed guest receipts before closing the day.' },
    ],
    relatedSlugs: [],
    lastReviewed: '2026-12-01',
  },
  {
    slug: 'zh-folio-receipt',
    title: '退房结账与电子发票打印指南',
    summary: '为离店客人生成带二维码的官方账单。',
    category: 'payments-ledgers',
    keywords: ['账单', '发票', '二维码'],
    blocks: [
      { type: 'paragraph', text: '点击下载电子账单 PDF 即可打印向量二维码收据。' },
    ],
    relatedSlugs: [],
    lastReviewed: '2026-12-01',
  },
];

describe('WASM multilingual fuzzy BM25 help search', () => {
  beforeAll(() => {
    const bytes = readWasmBinary('src/wasm/core-pkg/hotel_erp_core_wasm_bg.wasm');
    initErpWasmSync(bytes);
  });

  afterAll(() => {
    resetErpWasmForTests();
  });

  it('matches misspelled English terms via Damerau-Levenshtein <= 1', () => {
    const hits = searchArticlesFast(SAMPLE_ARTICLES, 'pasport');
    expect(hits.length).toBeGreaterThan(0);
    expect(hits[0].article.slug).toBe('walkin-checkin');
  });

  it('expands cross-lingual Malay/hotel synonyms via built-in synonym index', () => {
    const hits = searchArticlesFast(SAMPLE_ARTICLES, 'resit');
    expect(hits.length).toBeGreaterThan(0);
    expect(hits[0].article.slug).toBe('night-audit-close');
  });

  it('ranks Chinese CJK queries via multi-character bigram tokenization', () => {
    const hits = searchArticlesFast(SAMPLE_ARTICLES, '发票打印');
    expect(hits.length).toBeGreaterThan(0);
    expect(hits[0].article.slug).toBe('zh-folio-receipt');
  });

  it('falls back cleanly to JS search when WASM is not initialized', () => {
    resetErpWasmForTests();
    const fallbackHits = searchArticlesFast(SAMPLE_ARTICLES, 'night audit');
    expect(fallbackHits[0]?.article.slug).toBe('night-audit-close');
    initErpWasmSync(readWasmBinary('src/wasm/core-pkg/hotel_erp_core_wasm_bg.wasm'));
  });
});
