import React from 'react';
import {
  Table,
  TableBody,
  TableCell,
  TableContainer,
  TableHead,
  TableRow,
  TableSortLabel,
  Paper,
  Box,
  Tooltip,
  Typography,
  Skeleton,
} from '@mui/material';
import {
  flexRender,
  useTable,
  tableFeatures,
  rowSortingFeature,
  columnFilteringFeature,
  globalFilteringFeature,
  rowPaginationFeature,
  createSortedRowModel,
  createFilteredRowModel,
  createPaginatedRowModel,
  type ColumnDef as TanStackColumnDef,
  type SortingState,
  type ColumnFiltersState,
  type OnChangeFn,
  type RowData,
} from '@tanstack/react-table';
import { useTranslation } from '../../i18n';
import { useIsPhone } from '../../hooks/useIsPhone';
import {
  MAX_MULTI_SORT_LEVELS,
  compareNatural,
  getDefaultDescForKind,
  type SortFieldOption,
  type SortPreset,
} from '../../utils/sorting';
import { SortControl } from './SortControl';

/**
 * Feature sets stitched into the shared table. Both register
 * `rowPaginationFeature` so pagination state and APIs exist on either table;
 * only the paginated bundle registers the row model that actually slices rows
 * — the row model cannot be toggled after registration, so it is what makes
 * pagination opt-in per table.
 */
const baseTableFeatures = tableFeatures({
  rowSortingFeature,
  columnFilteringFeature,
  globalFilteringFeature,
  rowPaginationFeature,
  sortedRowModel: createSortedRowModel(),
  filteredRowModel: createFilteredRowModel(),
});

const paginatedTableFeatures = tableFeatures({
  rowSortingFeature,
  columnFilteringFeature,
  globalFilteringFeature,
  rowPaginationFeature,
  sortedRowModel: createSortedRowModel(),
  filteredRowModel: createFilteredRowModel(),
  paginatedRowModel: createPaginatedRowModel(),
});

/**
 * Column definitions are authored before a table instance exists, so they are
 * feature-agnostic (`any` TFeatures) and pick up `meta` typing from the global
 * `ColumnMeta` augmentation in `src/types/tanstack-table.d.ts`.
 */
export type ColumnDef<TData extends RowData, TValue = unknown> = TanStackColumnDef<any, TData, TValue>;

type DataTableFeatures = typeof baseTableFeatures | typeof paginatedTableFeatures;

export interface DataTableProps<TData extends RowData> {
  data: TData[];
  columns: ColumnDef<TData, any>[];
  emptyMessage?: React.ReactNode;
  loading?: boolean;
  loadingRowCount?: number;
  /**
   * Below the `sm` breakpoint the table swaps to a card list — wide tables are
   * unusable on phones. Supplying this renderer opts the surface in; without
   * it the table scrolls horizontally as before.
   */
  renderMobileCard?: (row: TData) => React.ReactNode;
  /**
   * Omit outer `p: 2` on mobile card wrappers — use when `renderMobileCard`
   * renders `<MobileCardRow />`, which already owns its horizontal/vertical padding.
   */
  mobileCardFlush?: boolean;
  globalFilter?: string;
  onRowClick?: (row: TData) => void;
  initialSorting?: SortingState;
  /** Controlled sorting state (e.g. URL-synced or server-sorted tables). */
  sorting?: SortingState;
  /** Callback when sorting changes in controlled mode. */
  onSortingChange?: OnChangeFn<SortingState>;
  /** Set true when rows are already sorted by the server. */
  manualSorting?: boolean;
  /** Enable multi-column sorting via Shift+click and SortControl (default true). */
  enableMultiSort?: boolean;
  /** Maximum stacked sort columns (default 5). */
  maxMultiSortColCount?: number;
  /** Default sorting state restored when clicking Reset inside SortControl. */
  defaultSorting?: SortingState;
  /** Optional 1-click multi-sort presets rendered inside SortControl. */
  sortPresets?: SortPreset[];
  /**
   * Controls when the inline `SortControl` bar renders above the table:
   * - `'auto'` (default): renders on mobile card lists and whenever ≥1 sort is active
   * - `'always'`: always renders when ≥1 sortable column exists
   * - `'never'`: hides the sort bar (column headers still sort)
   */
  showSortBar?: 'auto' | 'always' | 'never';
  /** Optional left-side slot inside the sort bar (e.g. count or summary). */
  sortBarStart?: React.ReactNode;
  initialColumnFilters?: ColumnFiltersState;
  pageSize?: number;
  enablePagination?: boolean;
  containerProps?: React.ComponentProps<typeof TableContainer> & { component?: React.ElementType };
  /** Extra props spread onto the underlying MUI `<Table>`. */
  tableProps?: React.ComponentProps<typeof Table>;
  /** Extra props merged onto each rendered data `<TableRow>`. */
  getRowProps?: (row: TData) => React.ComponentProps<typeof TableRow> | undefined;
  /** Optional expanded content rendered immediately beneath an expanded row. */
  renderExpandedRow?: (row: TData) => React.ReactNode;
  /** Controls which rows currently show `renderExpandedRow`. */
  isRowExpanded?: (row: TData) => boolean;
  /** Extra props spread onto the mobile card list wrapper `<Box>`. */
  mobileListProps?: React.ComponentProps<typeof Box>;
  /** Override mobile card breakpoint detection when needed (defaults to `useIsPhone()`). */
  isMobile?: boolean;
  getRowId?: (row: TData, index: number) => string;
}

export function DataTable<TData extends RowData>({
  data,
  columns,
  emptyMessage,
  loading = false,
  loadingRowCount = 6,
  renderMobileCard,
  mobileCardFlush = false,
  globalFilter,
  onRowClick,
  initialSorting,
  sorting: controlledSorting,
  onSortingChange: controlledOnSortingChange,
  manualSorting = false,
  enableMultiSort = true,
  maxMultiSortColCount = MAX_MULTI_SORT_LEVELS,
  defaultSorting,
  sortPresets,
  showSortBar = 'auto',
  sortBarStart,
  initialColumnFilters,
  pageSize,
  enablePagination = false,
  containerProps,
  tableProps,
  getRowProps,
  renderExpandedRow,
  isRowExpanded,
  mobileListProps,
  isMobile,
  getRowId,
}: DataTableProps<TData>) {
  const { t } = useTranslation('common');
  const [internalSorting, setInternalSorting] = React.useState<SortingState>(
    initialSorting ?? defaultSorting ?? [],
  );
  const [columnFilters, setColumnFilters] = React.useState<ColumnFiltersState>(initialColumnFilters ?? []);
  const resolvedEmptyMessage = emptyMessage ?? t('table.empty');

  const isControlledSorting = controlledSorting !== undefined;
  const effectiveSorting = isControlledSorting ? controlledSorting : internalSorting;

  const handleSortingChange: OnChangeFn<SortingState> = React.useCallback(
    (updaterOrValue) => {
      if (isControlledSorting) {
        controlledOnSortingChange?.(updaterOrValue);
      } else {
        setInternalSorting(updaterOrValue);
      }
    },
    [controlledOnSortingChange, isControlledSorting],
  );

  const normalizedColumns = React.useMemo(
    () =>
      columns.map((col) => {
        const kind = col.meta?.sortKind;
        const needsNaturalSortFn = kind === 'alphanumeric' && col.sortFn === undefined;
        const needsDefaultDesc = kind !== undefined && col.sortDescFirst === undefined;
        if (!needsNaturalSortFn && !needsDefaultDesc) return col;
        return {
          ...col,
          ...(needsDefaultDesc ? { sortDescFirst: getDefaultDescForKind(kind) } : {}),
          ...(needsNaturalSortFn
            ? {
                sortFn: (rowA: { getValue: (id: string) => unknown }, rowB: { getValue: (id: string) => unknown }, columnId: string) =>
                  compareNatural(rowA.getValue(columnId), rowB.getValue(columnId)),
              }
            : {}),
        };
      }),
    [columns],
  );

  const table = useTable<DataTableFeatures, TData>({
    features: enablePagination ? paginatedTableFeatures : baseTableFeatures,
    data,
    columns: normalizedColumns as TanStackColumnDef<DataTableFeatures, TData>[],
    state: {
      sorting: effectiveSorting,
      columnFilters,
      globalFilter,
    },
    onSortingChange: handleSortingChange,
    onColumnFiltersChange: setColumnFilters,
    manualSorting,
    enableMultiSort,
    maxMultiSortColCount,
    initialState: enablePagination && pageSize ? { pagination: { pageSize, pageIndex: 0 } } : undefined,
    getRowId,
  });

  const rows = table.getRowModel().rows;
  const isPhone = useIsPhone();
  const isMobileList = (isMobile ?? isPhone) && Boolean(renderMobileCard);
  const colSpan = table.getAllLeafColumns().length || columns.length;

  const sortableFields = React.useMemo<SortFieldOption[]>(() => {
    const out: SortFieldOption[] = [];
    const visit = (cols: ColumnDef<TData, any>[]) => {
      for (const col of cols) {
        if ('columns' in col && Array.isArray(col.columns)) {
          visit(col.columns as ColumnDef<TData, any>[]);
          continue;
        }
        const accessorKey = 'accessorKey' in col ? col.accessorKey : undefined;
        const accessorFn = 'accessorFn' in col ? col.accessorFn : undefined;
        const hasAccessor = accessorKey !== undefined || accessorFn !== undefined;
        const canSort = col.enableSorting !== false && hasAccessor;
        if (!canSort) continue;
        const id = col.id ?? (typeof accessorKey === 'string' ? accessorKey : '');
        if (!id) continue;
        const label =
          col.meta?.sortLabel ??
          (typeof col.header === 'string' && col.header.trim() ? col.header : id);
        out.push({
          id,
          label,
          kind: col.meta?.sortKind,
          defaultDesc: col.sortDescFirst,
        });
      }
    };
    visit(normalizedColumns);
    return out;
  }, [normalizedColumns]);

  const shouldShowSortBar =
    showSortBar !== 'never' &&
    sortableFields.length > 0 &&
    (showSortBar === 'always' || isMobileList || effectiveSorting.length > 0);

  const emptyState = (
    <Box sx={{ py: 4, textAlign: 'center' }}>
      {typeof resolvedEmptyMessage === 'string' ? (
        <Typography sx={{ color: "text.secondary" }}>{resolvedEmptyMessage}</Typography>
      ) : (
        resolvedEmptyMessage
      )}
    </Box>
  );

  return (
    <TableContainer component={Paper} sx={{ borderRadius: 2 }} {...containerProps}>
      {shouldShowSortBar ? (
        <Box
          sx={{
            px: 2,
            py: 1,
            display: 'flex',
            alignItems: 'center',
            justifyContent: sortBarStart ? 'space-between' : 'flex-end',
            flexWrap: 'wrap',
            gap: 1,
            borderBottom: '1px solid',
            borderColor: 'divider',
            bgcolor: 'var(--hotel-surface-raised)',
          }}
        >
          {sortBarStart ? (
            <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>{sortBarStart}</Box>
          ) : null}
          <SortControl
            fields={sortableFields}
            sorting={effectiveSorting}
            onChange={(next) => handleSortingChange(next)}
            defaultSorting={defaultSorting}
            presets={sortPresets}
            maxLevels={maxMultiSortColCount}
            showChips={isMobileList || effectiveSorting.length > 1 ? 'always' : 'never'}
          />
        </Box>
      ) : null}

      {isMobileList ? (
        <Box aria-busy={loading || undefined} {...mobileListProps}>
          {loading ? (
            Array.from({ length: Math.min(loadingRowCount, 4) }).map((_, i) => (
              <Box key={`loading-card-${i}`} sx={{ p: 2, borderBottom: '1px solid', borderColor: 'divider' }}>
                <Skeleton variant="text" width="55%" sx={{ fontSize: '1rem' }} />
                <Skeleton variant="text" width="80%" />
                <Skeleton variant="text" width="40%" />
              </Box>
            ))
          ) : rows.length === 0 ? (
            emptyState
          ) : (
            rows.map((row) => {
              const expanded = Boolean(renderExpandedRow && isRowExpanded?.(row.original));
              return (
                <Box
                  key={row.id}
                  onClick={onRowClick ? () => onRowClick(row.original) : undefined}
                  sx={{
                    p: mobileCardFlush ? 0 : 2,
                    borderBottom: '1px solid',
                    borderColor: 'divider',
                    cursor: onRowClick ? 'pointer' : undefined,
                    '&:last-child': { borderBottom: 0 },
                    ...(onRowClick && { '&:hover': { bgcolor: 'action.hover' } }),
                  }}
                >
                  {renderMobileCard!(row.original)}
                  {expanded ? (
                    <Box sx={{ px: mobileCardFlush ? 2 : 0, pb: mobileCardFlush ? 2 : 0, pt: 1 }}>
                      {renderExpandedRow!(row.original)}
                    </Box>
                  ) : null}
                </Box>
              );
            })
          )}
        </Box>
      ) : (
      <Table aria-busy={loading || undefined} {...tableProps}>
        <TableHead>
          {table.getHeaderGroups().map((headerGroup) => (
            <TableRow key={headerGroup.id}>
              {headerGroup.headers.map((header) => {
                const canSort = header.column.getCanSort();
                const sortDir = header.column.getIsSorted();
                const sortIndex = header.column.getSortIndex();
                const sortLabelContent = (
                  <TableSortLabel
                    active={Boolean(sortDir)}
                    direction={sortDir === 'desc' ? 'desc' : 'asc'}
                    onClick={header.column.getToggleSortingHandler()}
                  >
                    {flexRender(header.column.columnDef.header, header.getContext())}
                    {effectiveSorting.length > 1 && sortIndex >= 0 ? (
                      <Box
                        component="span"
                        aria-hidden="true"
                        sx={{
                          ml: 0.5,
                          width: 16,
                          height: 16,
                          borderRadius: '50%',
                          display: 'inline-flex',
                          alignItems: 'center',
                          justifyContent: 'center',
                          fontSize: '0.68rem',
                          fontWeight: 700,
                          lineHeight: 1,
                          bgcolor: 'color-mix(in srgb, var(--hotel-primary) 18%, transparent)',
                          color: 'var(--hotel-primary-text)',
                        }}
                      >
                        {sortIndex + 1}
                      </Box>
                    ) : null}
                  </TableSortLabel>
                );

                return (
                  <TableCell
                    key={header.id}
                    align={header.column.columnDef.meta?.align ?? 'left'}
                    sortDirection={sortDir === 'asc' ? 'asc' : sortDir === 'desc' ? 'desc' : false}
                    sx={{ fontWeight: 600 }}
                  >
                    {header.isPlaceholder ? null : canSort ? (
                      enableMultiSort && sortableFields.length > 1 ? (
                        <Tooltip title={t('sort.headerHint')} describeChild enterDelay={500}>
                          {sortLabelContent}
                        </Tooltip>
                      ) : (
                        sortLabelContent
                      )
                    ) : (
                      flexRender(header.column.columnDef.header, header.getContext())
                    )}
                  </TableCell>
                );
              })}
            </TableRow>
          ))}
        </TableHead>
        <TableBody>
          {loading ? (
            Array.from({ length: loadingRowCount }).map((_, rowIndex) => (
              <TableRow key={`loading-${rowIndex}`}>
                {table.getAllLeafColumns().map((column, colIndex) => (
                  <TableCell key={column.id} align={column.columnDef.meta?.align ?? 'left'}>
                    <Skeleton
                      variant="text"
                      width={`${88 - ((rowIndex + colIndex) % 3) * 16}%`}
                      sx={{ fontSize: '0.9rem' }}
                    />
                  </TableCell>
                ))}
              </TableRow>
            ))
          ) : rows.length === 0 ? (
            <TableRow>
              <TableCell colSpan={colSpan} align="center" sx={{ py: 4 }}>
                {typeof resolvedEmptyMessage === 'string' ? (
                  <Typography sx={{
                    color: "text.secondary"
                  }}>{resolvedEmptyMessage}</Typography>
                ) : (
                  resolvedEmptyMessage
                )}
              </TableCell>
            </TableRow>
          ) : (
            rows.map((row) => {
              const rowProps = getRowProps?.(row.original);
              const { sx: customSx, hover: customHover, onClick: customOnClick, ...restRowProps } = rowProps ?? {};
              const expanded = Boolean(renderExpandedRow && isRowExpanded?.(row.original));
              const mergedSx = customSx
                ? [
                    onRowClick ? { cursor: 'pointer' } : false,
                    ...(Array.isArray(customSx) ? customSx : [customSx]),
                  ].filter(Boolean)
                : onRowClick
                  ? { cursor: 'pointer' }
                  : undefined;

              return (
                <React.Fragment key={row.id}>
                  <TableRow
                    hover={customHover ?? Boolean(onRowClick)}
                    onClick={customOnClick ?? (onRowClick ? () => onRowClick(row.original) : undefined)}
                    sx={mergedSx as React.ComponentProps<typeof TableRow>['sx']}
                    {...restRowProps}
                  >
                    {row.getAllCells().map((cell) => (
                      <TableCell
                        key={cell.id}
                        align={cell.column.columnDef.meta?.align ?? 'left'}
                        onClick={cell.column.columnDef.meta?.stopRowClick ? (e) => e.stopPropagation() : undefined}
                      >
                        {flexRender(cell.column.columnDef.cell, cell.getContext())}
                      </TableCell>
                    ))}
                  </TableRow>
                  {expanded ? (
                    <TableRow>
                      <TableCell colSpan={colSpan}>
                        {renderExpandedRow!(row.original)}
                      </TableCell>
                    </TableRow>
                  ) : null}
                </React.Fragment>
              );
            })
          )}
        </TableBody>
      </Table>
      )}
      {enablePagination && rows.length > 0 && (
        <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'flex-end', gap: 1.5, p: 1.5, borderTop: '1px solid', borderColor: 'divider' }}>
          <Typography variant="caption" sx={{
            color: "text.secondary"
          }}>
            {t('pagination.pageOf', {
              page: table.state.pagination.pageIndex + 1,
              pages: table.getPageCount() || 1,
            })}
          </Typography>
          <Box
            component="button"
            aria-label={t('pagination.previous')}
            onClick={() => table.previousPage()}
            disabled={!table.getCanPreviousPage()}
            sx={{ minWidth: 40, minHeight: 40, '@media (pointer: coarse)': { minWidth: 44, minHeight: 44 }, display: 'inline-flex', alignItems: 'center', justifyContent: 'center', px: 1, py: 0.5, cursor: 'pointer', border: '1px solid', borderColor: 'divider', borderRadius: 1, bgcolor: 'background.paper', color: 'text.primary', '&:disabled': { opacity: 0.4, cursor: 'default' } }}
          >
            ‹
          </Box>
          <Box
            component="button"
            aria-label={t('pagination.next')}
            onClick={() => table.nextPage()}
            disabled={!table.getCanNextPage()}
            sx={{ minWidth: 40, minHeight: 40, '@media (pointer: coarse)': { minWidth: 44, minHeight: 44 }, display: 'inline-flex', alignItems: 'center', justifyContent: 'center', px: 1, py: 0.5, cursor: 'pointer', border: '1px solid', borderColor: 'divider', borderRadius: 1, bgcolor: 'background.paper', color: 'text.primary', '&:disabled': { opacity: 0.4, cursor: 'default' } }}
          >
            ›
          </Box>
        </Box>
      )}
    </TableContainer>
  );
}
