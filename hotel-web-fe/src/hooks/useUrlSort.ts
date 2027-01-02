import { useCallback, useMemo, useState } from 'react';
import type { OnChangeFn, SortingState } from '@tanstack/react-table';
import { useSearchParams } from '../router';
import {
  MAX_MULTI_SORT_LEVELS,
  areSortStatesEqual,
  normalizeSortingState,
  parseSort,
  serializeSort,
} from '../utils/sorting';

export interface UseUrlSortOptions {
  param?: string;
  allowed: readonly string[];
  defaultSort: SortingState;
  maxKeys?: number;
  resetParams?: readonly string[];
  onSortChange?: (next: SortingState) => void;
}

export interface UseUrlSortResult {
  sorting: SortingState;
  setSorting: OnChangeFn<SortingState>;
  resetSorting: () => void;
  isDefault: boolean;
}

/**
 * Syncs a `SortingState` with a URL query parameter (`?sort=field:dir,...`),
 * omitting the param when it matches `defaultSort` to keep default URLs clean.
 * Mirrors the latest user interaction against the current `urlRaw` so tests
 * that stub `setSearchParams` with a no-op `vi.fn()` still update interactively.
 */
export function useUrlSort({
  param = 'sort',
  allowed,
  defaultSort,
  maxKeys = MAX_MULTI_SORT_LEVELS,
  resetParams,
  onSortChange,
}: UseUrlSortOptions): UseUrlSortResult {
  const [searchParams, setSearchParams] = useSearchParams();
  const allowedKey = allowed.join(',');
  const defaultKey = serializeSort(defaultSort);
  const resetParamsKey = resetParams?.join(',') ?? '';

  const normalizedDefault = useMemo(
    () => normalizeSortingState(defaultSort, allowed, maxKeys),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [allowedKey, defaultKey, maxKeys],
  );

  const urlRaw = searchParams.get(param);
  const [optimistic, setOptimistic] = useState<{
    baseUrlRaw: string | null;
    sorting: SortingState;
  } | null>(null);

  const sorting = useMemo(() => {
    if (optimistic && optimistic.baseUrlRaw === urlRaw) {
      return optimistic.sorting;
    }
    return parseSort(urlRaw, allowed, normalizedDefault, maxKeys);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [optimistic, urlRaw, allowedKey, normalizedDefault, maxKeys]);

  const applySorting = useCallback(
    (nextRaw: SortingState) => {
      const normalized = normalizeSortingState(nextRaw, allowed, maxKeys);
      const effective = normalized.length > 0 ? normalized : normalizedDefault;

      setOptimistic({ baseUrlRaw: urlRaw, sorting: effective });

      const nextParams = new URLSearchParams(searchParams);
      if (resetParams) {
        for (const resetKey of resetParams) {
          nextParams.delete(resetKey);
        }
      }
      if (areSortStatesEqual(effective, normalizedDefault)) {
        nextParams.delete(param);
      } else {
        nextParams.set(param, serializeSort(effective));
      }
      setSearchParams(nextParams, { replace: true });
      onSortChange?.(effective);
    },
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [allowedKey, maxKeys, normalizedDefault, onSortChange, param, resetParamsKey, searchParams, setSearchParams, urlRaw],
  );

  const setSorting: OnChangeFn<SortingState> = useCallback(
    (updaterOrValue) => {
      const next =
        typeof updaterOrValue === 'function' ? updaterOrValue(sorting) : updaterOrValue;
      applySorting(next);
    },
    [applySorting, sorting],
  );

  const resetSorting = useCallback(() => {
    applySorting(normalizedDefault);
  }, [applySorting, normalizedDefault]);

  const isDefault = useMemo(
    () => areSortStatesEqual(sorting, normalizedDefault),
    [sorting, normalizedDefault],
  );

  return {
    sorting,
    setSorting,
    resetSorting,
    isDefault,
  };
}
