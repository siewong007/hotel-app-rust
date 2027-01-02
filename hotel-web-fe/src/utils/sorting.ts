import type { ColumnSort, SortingState } from '@tanstack/react-table';

export type SortFieldKind = 'text' | 'date' | 'number' | 'alphanumeric' | 'status' | 'default';

export interface SortFieldOption {
  id: string;
  label: string;
  kind?: SortFieldKind;
  defaultDesc?: boolean;
}

export interface SortPreset {
  id: string;
  label: string;
  sorting: SortingState;
}

export const MAX_MULTI_SORT_LEVELS = 5;

const naturalCollator = new Intl.Collator(undefined, {
  numeric: true,
  sensitivity: 'base',
});

/**
 * Returns the most intuitive initial sort direction when a user picks an
 * unsorted column: newest/highest first for dates and numbers, A->Z / 1->9
 * otherwise.
 */
export function getDefaultDescForKind(kind?: SortFieldKind): boolean {
  return kind === 'date' || kind === 'number';
}

export type SortTranslateFn = (key: string) => string;

/**
 * Resolves a human-friendly direction label via literal translation keys so
 * static i18n key-usage checks can verify every key.
 */
export function getSortDirectionLabel(
  t: SortTranslateFn,
  kind: SortFieldKind | undefined,
  desc: boolean,
): string {
  switch (kind) {
    case 'text':
      return desc ? t('common:sort.dir.text.desc') : t('common:sort.dir.text.asc');
    case 'date':
      return desc ? t('common:sort.dir.date.desc') : t('common:sort.dir.date.asc');
    case 'number':
      return desc ? t('common:sort.dir.number.desc') : t('common:sort.dir.number.asc');
    case 'alphanumeric':
      return desc ? t('common:sort.dir.alphanumeric.desc') : t('common:sort.dir.alphanumeric.asc');
    case 'status':
      return desc ? t('common:sort.dir.status.desc') : t('common:sort.dir.status.asc');
    default:
      return desc ? t('common:sort.dir.default.desc') : t('common:sort.dir.default.asc');
  }
}

/**
 * Normalizes a `SortingState` by deduplicating column IDs (first wins) and
 * capping to `maxKeys`.
 */
export function normalizeSortingState(
  sorting: SortingState,
  allowedIds?: readonly string[],
  maxKeys = MAX_MULTI_SORT_LEVELS,
): SortingState {
  const allowedSet = allowedIds ? new Set(allowedIds) : null;
  const seen = new Set<string>();
  const out: SortingState = [];

  for (const item of sorting) {
    if (!item.id) continue;
    if (allowedSet && !allowedSet.has(item.id)) continue;
    if (seen.has(item.id)) continue;
    seen.add(item.id);
    out.push({ id: item.id, desc: Boolean(item.desc) });
    if (out.length >= maxKeys) break;
  }

  return out;
}

/**
 * Serializes `SortingState` to `field:dir,field2:dir`.
 */
export function serializeSort(sorting: SortingState): string {
  return sorting.map((s) => `${s.id}:${s.desc ? 'desc' : 'asc'}`).join(',');
}

/**
 * Parses a URL/query `sort` string (`field:dir,field2:dir`) against an allow-list
 * of field IDs, falling back to `fallback` when empty or invalid.
 */
export function parseSort(
  raw: string | null | undefined,
  allowedIds: readonly string[],
  fallback: SortingState = [],
  maxKeys = MAX_MULTI_SORT_LEVELS,
): SortingState {
  const trimmed = raw?.trim();
  if (!trimmed) {
    return normalizeSortingState(fallback, allowedIds, maxKeys);
  }

  const allowedSet = new Set(allowedIds);
  const seen = new Set<string>();
  const parsed: ColumnSort[] = [];

  for (const token of trimmed.split(',')) {
    const clean = token.trim();
    if (!clean) continue;
    const colonIdx = clean.indexOf(':');
    const id = (colonIdx >= 0 ? clean.slice(0, colonIdx) : clean).trim();
    const rawDir = colonIdx >= 0 ? clean.slice(colonIdx + 1).trim().toLowerCase() : '';
    if (!id || !allowedSet.has(id) || seen.has(id)) continue;
    seen.add(id);
    parsed.push({ id, desc: rawDir === 'desc' });
    if (parsed.length >= maxKeys) break;
  }

  return parsed.length > 0 ? parsed : normalizeSortingState(fallback, allowedIds, maxKeys);
}

export function areSortStatesEqual(a: SortingState, b: SortingState): boolean {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i += 1) {
    if (a[i].id !== b[i].id || Boolean(a[i].desc) !== Boolean(b[i].desc)) {
      return false;
    }
  }
  return true;
}

/**
 * Converts a `SortingState` into REST/gRPC sort parameters: `sort` carries the
 * full multi-sort chain while `sort_by`/`sort_order` reflect the primary key
 * for backwards compatibility.
 */
export function toApiSortParams(sorting: SortingState): {
  sort?: string;
  sort_by?: string;
  sort_order?: 'asc' | 'desc';
} {
  if (sorting.length === 0) return {};
  const primary = sorting[0];
  return {
    sort: serializeSort(sorting),
    sort_by: primary.id,
    sort_order: primary.desc ? 'desc' : 'asc',
  };
}

/**
 * Natural alphanumeric comparison (`102` before `1001`, `A2` before `A10`) with
 * `null`/`undefined`/blank strings pushed last on ascending comparisons.
 */
export function compareNatural(a: unknown, b: unknown): number {
  const sa = a == null ? '' : String(a).trim();
  const sb = b == null ? '' : String(b).trim();
  if (!sa && !sb) return 0;
  if (!sa) return 1;
  if (!sb) return -1;
  return naturalCollator.compare(sa, sb);
}

/**
 * Sorts a copy of `items` using an ordered `SortingState` and per-field
 * comparators, plus an optional deterministic tie-breaker.
 */
export function applyClientMultiSort<T>(
  items: readonly T[],
  sorting: SortingState,
  comparators: Record<string, (a: T, b: T) => number>,
  tieBreaker?: (a: T, b: T) => number,
): T[] {
  const copy = [...items];
  copy.sort((a, b) => {
    for (const clause of sorting) {
      const cmp = comparators[clause.id];
      if (!cmp) continue;
      const result = cmp(a, b);
      if (result !== 0) {
        return clause.desc ? -result : result;
      }
    }
    return tieBreaker ? tieBreaker(a, b) : 0;
  });
  return copy;
}
