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
  type RowData,
} from '@tanstack/react-table';
import { useTranslation } from '../../i18n';
import { useIsPhone } from '../../hooks/useIsPhone';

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
  const [sorting, setSorting] = React.useState<SortingState>(initialSorting ?? []);
  const [columnFilters, setColumnFilters] = React.useState<ColumnFiltersState>(initialColumnFilters ?? []);
  const resolvedEmptyMessage = emptyMessage ?? t('table.empty');

  const table = useTable<DataTableFeatures, TData>({
    features: enablePagination ? paginatedTableFeatures : baseTableFeatures,
    data,
    columns: columns as TanStackColumnDef<DataTableFeatures, TData>[],
    state: {
      sorting,
      columnFilters,
      globalFilter,
    },
    onSortingChange: setSorting,
    onColumnFiltersChange: setColumnFilters,
    initialState: enablePagination && pageSize ? { pagination: { pageSize, pageIndex: 0 } } : undefined,
    getRowId,
  });

  const rows = table.getRowModel().rows;
  const isPhone = useIsPhone();
  const isMobileList = (isMobile ?? isPhone) && Boolean(renderMobileCard);
  const colSpan = table.getAllLeafColumns().length || columns.length;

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
                return (
                  <TableCell
                    key={header.id}
                    align={header.column.columnDef.meta?.align ?? 'left'}
                    sx={{ fontWeight: 600 }}
                  >
                    {header.isPlaceholder ? null : canSort ? (
                      <TableSortLabel
                        active={Boolean(sortDir)}
                        direction={sortDir === 'desc' ? 'desc' : 'asc'}
                        onClick={header.column.getToggleSortingHandler()}
                      >
                        {flexRender(header.column.columnDef.header, header.getContext())}
                      </TableSortLabel>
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
