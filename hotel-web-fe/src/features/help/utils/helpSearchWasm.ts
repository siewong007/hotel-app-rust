import { HELP_SEARCH_MAX_RESULTS } from '../constants';
import { articleBodyText, HELP_SYNONYMS, searchArticles } from '../utils';
import type { HelpArticle, HelpSearchHit } from '../types';
import { HelpSearchIndex } from '../../../wasm/core-pkg/hotel_erp_core_wasm';
import { isErpWasmReady, preloadErpWasm } from '../../../wasm/erpWasmRuntime';

interface WasmSearchResultRow {
  id: string;
  score: number;
  matched_terms?: string[];
}

const indexedArticlesCache = new WeakMap<HelpArticle[], HelpSearchIndex>();

export function disposeHelpSearchIndex(articles: HelpArticle[]): void {
  const cached = indexedArticlesCache.get(articles);
  if (cached) {
    indexedArticlesCache.delete(articles);
    try {
      cached.free();
    } catch {
      // Ignore already-freed WASM instances.
    }
  }
}

export interface SearchableItemDoc {
  id: string;
  title: string;
  summary: string;
  category: string;
  keywords: string[];
}

/**
 * Managed wrapper over WASM `HelpSearchIndex` for arbitrary item lists
 * (e.g. CommandPalette navigation/actions) with deterministic `.free()`.
 */
export class ManagedSearchIndex {
  private index: HelpSearchIndex | null = null;
  private freed = false;

  constructor(docs: SearchableItemDoc[]) {
    if (isErpWasmReady() && docs.length > 0) {
      try {
        this.index = new HelpSearchIndex(
          JSON.stringify(
            docs.map((d) => ({
              id: d.id,
              title: d.title,
              summary: d.summary,
              category: d.category,
              role_group: 'all',
              tags: [],
              keywords: d.keywords,
              body: d.summary,
              synonyms: [],
            })),
          ),
        );
      } catch {
        this.index = null;
      }
    }
  }

  search(query: string, limit = 12): string[] {
    if (this.freed || !this.index) return [];
    try {
      const rawJson = this.index.search_json(JSON.stringify({ query, limit }));
      const rows = JSON.parse(rawJson) as WasmSearchResultRow[];
      return rows.map((r) => r.id);
    } catch {
      return [];
    }
  }

  free(): void {
    if (this.freed) return;
    this.freed = true;
    const instance = this.index;
    this.index = null;
    if (instance) {
      try {
        instance.free();
      } catch {
        // Ignore already-freed WASM instances.
      }
    }
  }
}

export function preloadHelpSearchWasm(): Promise<boolean> {
  return preloadErpWasm();
}

function collectDocSynonyms(article: HelpArticle, bodyLower: string): string[] {
  const haystack = `${article.title} ${article.summary} ${article.keywords.join(' ')} ${article.category} ${bodyLower}`.toLowerCase();
  const extra: string[] = [];
  for (const [synKey, targets] of Object.entries(HELP_SYNONYMS)) {
    if (targets.some((target) => haystack.includes(target))) {
      extra.push(synKey);
    }
  }
  return extra;
}

function getOrBuildIndex(articles: HelpArticle[]): HelpSearchIndex {
  const cached = indexedArticlesCache.get(articles);
  if (cached) return cached;

  const docs = articles.map((article) => {
    const body = articleBodyText(article);
    return {
      id: article.slug,
      title: article.title,
      summary: article.summary,
      category: article.category,
      role_group: 'all',
      tags: [],
      keywords: article.keywords,
      body,
      synonyms: collectDocSynonyms(article, body),
    };
  });

  const index = new HelpSearchIndex(JSON.stringify(docs));
  indexedArticlesCache.set(articles, index);
  return index;
}

/**
 * Searches help articles using the compiled Rust BM25 + Damerau-Levenshtein (<=1)
 * + CJK bigram inverted index when ERP WASM is ready, falling back seamlessly
 * to the pure-JS scorer when WASM has not loaded yet.
 */
export function searchArticlesFast(
  articles: HelpArticle[],
  query: string,
  limit = HELP_SEARCH_MAX_RESULTS,
): HelpSearchHit[] {
  const trimmed = query.trim();
  if (!trimmed || articles.length === 0) return [];

  if (isErpWasmReady()) {
    try {
      const index = getOrBuildIndex(articles);
      const rawJson = index.search_json(JSON.stringify({ query: trimmed, limit }));
      const rows = JSON.parse(rawJson) as WasmSearchResultRow[];
      const bySlug = new Map(articles.map((a) => [a.slug, a]));
      const out: HelpSearchHit[] = [];
      for (const row of rows) {
        const article = bySlug.get(row.id);
        if (article) {
          out.push({ article, score: row.score });
        }
      }
      return out;
    } catch {
      // Fallback to JS search on any serialization or index edge case
    }
  }

  return searchArticles(articles, trimmed, limit);
}
