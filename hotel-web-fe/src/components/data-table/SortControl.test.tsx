import { cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { SortingState } from '@tanstack/react-table';
import { SortControl } from './SortControl';
import type { SortFieldOption, SortPreset } from '../../utils/sorting';
import { expectNoAxeViolations } from '../../test/axe';

const mocks = vi.hoisted(() => ({
  isPhone: false,
}));

vi.mock('../../hooks/useIsPhone', () => ({
  useIsPhone: () => mocks.isPhone,
}));

const FIELDS: SortFieldOption[] = [
  { id: 'check_in_date', label: 'Check-in date', kind: 'date' },
  { id: 'room_number', label: 'Room #', kind: 'alphanumeric' },
  { id: 'guest_name', label: 'Guest name', kind: 'text' },
];

const DEFAULT_SORT: SortingState = [{ id: 'check_in_date', desc: true }];

const PRESETS: SortPreset[] = [
  { id: 'latest', label: 'Latest check-in', sorting: DEFAULT_SORT },
  {
    id: 'room-guest',
    label: 'Room # → Guest',
    sorting: [
      { id: 'room_number', desc: false },
      { id: 'guest_name', desc: false },
    ],
  },
];

describe('SortControl', () => {
  beforeEach(() => {
    mocks.isPhone = false;
  });

  afterEach(cleanup);

  it('opens popover, adds a secondary sort, flips direction, reorders, applies presets, and passes axe', async () => {
    const onChange = vi.fn();
    let currentSorting: SortingState = DEFAULT_SORT;
    const { container, rerender } = render(
      <SortControl
        fields={FIELDS}
        sorting={currentSorting}
        onChange={(next) => {
          currentSorting = next;
          onChange(next);
        }}
        defaultSorting={DEFAULT_SORT}
        presets={PRESETS}
        showChips="always"
      />,
    );

    const trigger = screen.getByRole('button', { name: 'Sort (1)' });
    fireEvent.click(trigger);

    const dialog = await screen.findByRole('presentation');
    expect(within(dialog).getByText('Sort order')).toBeTruthy();

    // Add secondary sort (picks first unused field: room_number asc)
    fireEvent.click(within(dialog).getByRole('button', { name: 'Add sort' }));
    expect(onChange).toHaveBeenLastCalledWith([
      { id: 'check_in_date', desc: true },
      { id: 'room_number', desc: false },
    ]);

    rerender(
      <SortControl
        fields={FIELDS}
        sorting={currentSorting}
        onChange={(next) => {
          currentSorting = next;
          onChange(next);
        }}
        defaultSorting={DEFAULT_SORT}
        presets={PRESETS}
        showChips="always"
      />,
    );

    // Move second level up to priority 1
    const moveUpButtons = screen.getAllByRole('button', { name: 'Move up' });
    fireEvent.click(moveUpButtons[1]);
    expect(onChange).toHaveBeenLastCalledWith([
      { id: 'room_number', desc: false },
      { id: 'check_in_date', desc: true },
    ]);

    // Apply preset
    fireEvent.click(screen.getByRole('button', { name: 'Room # → Guest' }));
    expect(onChange).toHaveBeenLastCalledWith([
      { id: 'room_number', desc: false },
      { id: 'guest_name', desc: false },
    ]);

    // Flip direction via active chip click
    rerender(
      <SortControl
        fields={FIELDS}
        sorting={currentSorting}
        onChange={(next) => {
          currentSorting = next;
          onChange(next);
        }}
        defaultSorting={DEFAULT_SORT}
        presets={PRESETS}
        showChips="always"
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: /Room #: A → Z \/ 1 → 9/ }));
    expect(onChange).toHaveBeenLastCalledWith([
      { id: 'room_number', desc: true },
      { id: 'guest_name', desc: false },
    ]);

    await expectNoAxeViolations(container);
  });

  it('renders inside a BottomSheet on phones', async () => {
    mocks.isPhone = true;
    const onChange = vi.fn();
    render(
      <SortControl
        fields={FIELDS}
        sorting={DEFAULT_SORT}
        onChange={onChange}
        defaultSorting={DEFAULT_SORT}
        presets={PRESETS}
      />,
    );

    fireEvent.click(screen.getByRole('button', { name: 'Sort (1)' }));
    expect(await screen.findByText('Sort order')).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Add sort' })).toBeTruthy();
  });
});
