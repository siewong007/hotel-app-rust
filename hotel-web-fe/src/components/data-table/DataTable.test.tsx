import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { DataTable, type ColumnDef } from './DataTable';
import { expectNoAxeViolations } from '../../test/axe';

interface SampleRow {
  id: number;
  name: string;
  count: number;
}

const columns: ColumnDef<SampleRow>[] = [
  { accessorKey: 'name', header: 'Name' },
  {
    accessorKey: 'count',
    header: 'Count',
    meta: { align: 'right' },
  },
];

const rows: SampleRow[] = [
  { id: 1, name: 'Beta', count: 20 },
  { id: 2, name: 'Alpha', count: 10 },
  { id: 3, name: 'Gamma', count: 30 },
];

describe('DataTable', () => {
  afterEach(cleanup);

  it('renders rows, supports sorting, and applies tableProps and getRowProps', async () => {
    const onRowClick = vi.fn();
    const { container } = render(
      <DataTable
        data={rows}
        columns={columns}
        getRowId={(r) => String(r.id)}
        tableProps={{ size: 'small', 'aria-label': 'Sample inventory table' }}
        getRowProps={(r) => ({
          'data-testid': `sample-row-${r.id}`,
          sx: r.id === 2 ? { opacity: 0.7 } : undefined,
        })}
        onRowClick={onRowClick}
      />,
    );

    expect(screen.getByRole('table', { name: 'Sample inventory table' })).toBeTruthy();
    const row2 = screen.getByTestId('sample-row-2');
    fireEvent.click(row2);
    expect(onRowClick).toHaveBeenCalledWith(rows[1]);

    // Click sort header to order by Name ascending
    fireEvent.click(screen.getByRole('button', { name: 'Name' }));
    const dataRows = screen.getAllByTestId(/sample-row-/);
    expect(dataRows[0].textContent).toContain('Alpha');

    await expectNoAxeViolations(container);
  });

  it('renders expanded rows on desktop when isRowExpanded is true', () => {
    render(
      <DataTable
        data={rows}
        columns={columns}
        getRowId={(r) => String(r.id)}
        isRowExpanded={(r) => r.id === 1}
        renderExpandedRow={(r) => <div>Expanded detail for {r.name}</div>}
      />,
    );

    expect(screen.getByText('Expanded detail for Beta')).toBeTruthy();
    expect(screen.queryByText('Expanded detail for Alpha')).toBeNull();
  });

  it('paginates rows when enablePagination is enabled', () => {
    render(
      <DataTable
        data={rows}
        columns={columns}
        getRowId={(r) => String(r.id)}
        enablePagination
        pageSize={2}
      />,
    );

    expect(screen.getByText('Beta')).toBeTruthy();
    expect(screen.getByText('Alpha')).toBeTruthy();
    expect(screen.queryByText('Gamma')).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: 'Next page' }));
    expect(screen.getByText('Gamma')).toBeTruthy();
    expect(screen.queryByText('Beta')).toBeNull();
  });

  it('renders mobile cards with mobileListProps, mobileCardFlush, and expanded content', () => {
    render(
      <DataTable
        data={rows.slice(0, 1)}
        columns={columns}
        isMobile
        mobileCardFlush
        mobileListProps={{ 'data-testid': 'mobile-card-list' } as React.ComponentProps<typeof import('@mui/material').Box>}
        renderMobileCard={(r) => <div>Card: {r.name}</div>}
        isRowExpanded={() => true}
        renderExpandedRow={(r) => <div>Mobile detail: {r.count}</div>}
      />,
    );

    const list = screen.getByTestId('mobile-card-list');
    expect(list.textContent).toContain('Card: Beta');
    expect(list.textContent).toContain('Mobile detail: 20');
  });

  it('supports Shift+click multi-sort with priority badges, natural room sort, and axe compliance', async () => {
    interface MultiRow {
      id: number;
      group: string;
      room: string;
    }
    const multiColumns: ColumnDef<MultiRow>[] = [
      { accessorKey: 'group', header: 'Group', meta: { sortKind: 'text' } },
      { accessorKey: 'room', header: 'Room', meta: { sortKind: 'alphanumeric' } },
    ];
    const multiRows: MultiRow[] = [
      { id: 1, group: 'B', room: '1001' },
      { id: 2, group: 'A', room: '1001' },
      { id: 3, group: 'A', room: '102' },
    ];

    const { container } = render(
      <DataTable
        data={multiRows}
        columns={multiColumns}
        getRowId={(r) => String(r.id)}
        getRowProps={(r) =>
          ({
            'data-testid': `multi-row-${r.id}`,
          }) as React.ComponentProps<typeof import('@mui/material').TableRow>
        }
      />,
    );

    // Primary sort by Group asc
    fireEvent.click(screen.getByRole('button', { name: 'Group' }));
    // Shift+click Room asc
    fireEvent.click(screen.getByRole('button', { name: 'Room' }), { shiftKey: true });

    const ordered = screen.getAllByTestId(/multi-row-/);
    expect(ordered.map((el) => el.getAttribute('data-testid'))).toEqual([
      'multi-row-3', // A, 102
      'multi-row-2', // A, 1001
      'multi-row-1', // B, 1001
    ]);

    const groupHeader = screen.getByRole('columnheader', { name: 'Group' });
    expect(groupHeader.getAttribute('aria-sort')).toBe('ascending');
    expect(screen.getByRole('button', { name: 'Sort (2)' })).toBeTruthy();

    await expectNoAxeViolations(container);
  });

  it('supports controlled manualSorting without re-sorting client rows and renders SortControl on mobile', () => {
    const onSortingChange = vi.fn();
    render(
      <DataTable
        data={rows}
        columns={columns}
        getRowId={(r) => String(r.id)}
        getRowProps={(r) =>
          ({
            'data-testid': `manual-row-${r.id}`,
          }) as React.ComponentProps<typeof import('@mui/material').TableRow>
        }
        manualSorting
        sorting={[{ id: 'name', desc: false }]}
        onSortingChange={onSortingChange}
      />,
    );

    // Server order is preserved (Beta remains first even though sorting says name asc)
    const initial = screen.getAllByTestId(/manual-row-/);
    expect(initial[0].textContent).toContain('Beta');

    fireEvent.click(screen.getByRole('button', { name: 'Count' }));
    expect(onSortingChange).toHaveBeenCalled();

    cleanup();

    render(
      <DataTable
        data={rows}
        columns={columns}
        isMobile
        renderMobileCard={(r) => <div data-testid="mobile-card-item">{r.name}</div>}
      />,
    );
    expect(screen.getByRole('button', { name: 'Sort' })).toBeTruthy();
  });
});
