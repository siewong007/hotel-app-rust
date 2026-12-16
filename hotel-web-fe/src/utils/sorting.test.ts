import { describe, expect, it } from 'vitest';
import {
  applyClientMultiSort,
  areSortStatesEqual,
  compareNatural,
  getDefaultDescForKind,
  parseSort,
  serializeSort,
  toApiSortParams,
} from './sorting';

describe('sorting utilities', () => {
  it('round-trips multi-sort serialization and parsing with allow-list filtering', () => {
    const allowed = ['check_in_date', 'room_number', 'guest_name', 'status', 'created_at', 'amount'];
    const fallback = [{ id: 'created_at', desc: true }];

    const parsed = parseSort(
      'check_in_date:desc, room_number, unknown_col:asc, room_number:desc, guest_name:ASC',
      allowed,
      fallback,
    );
    expect(parsed).toEqual([
      { id: 'check_in_date', desc: true },
      { id: 'room_number', desc: false },
      { id: 'guest_name', desc: false },
    ]);
    expect(serializeSort(parsed)).toBe('check_in_date:desc,room_number:asc,guest_name:asc');
  });

  it('caps multi-sort keys and falls back when input is empty or invalid', () => {
    const allowed = ['a', 'b', 'c', 'd', 'e', 'f'];
    const fallback = [{ id: 'a', desc: true }];

    expect(parseSort('invalid;DROP TABLE', allowed, fallback)).toEqual(fallback);
    expect(parseSort('', allowed, fallback)).toEqual(fallback);
    expect(parseSort('a:asc,b:desc,c:asc,d:desc,e:asc,f:desc', allowed, fallback)).toHaveLength(5);
  });

  it('maps SortingState to API parameters with primary fallback fields', () => {
    expect(toApiSortParams([])).toEqual({});
    expect(
      toApiSortParams([
        { id: 'balance_due', desc: true },
        { id: 'room_number', desc: false },
      ]),
    ).toEqual({
      sort: 'balance_due:desc,room_number:asc',
      sort_by: 'balance_due',
      sort_order: 'desc',
    });
  });

  it('compares room and folio strings naturally and pushes blanks last', () => {
    const rooms = ['1001', 'A10', '', '102', 'A2', null];
    const sorted = [...rooms].sort(compareNatural);
    expect(sorted).toEqual(['102', '1001', 'A2', 'A10', '', null]);
  });

  it('applies multi-column client sorting with deterministic tie-breaker', () => {
    const items = [
      { id: 1, floor: 2, room: '205' },
      { id: 2, floor: 1, room: '102' },
      { id: 3, floor: 1, room: '1001' },
      { id: 4, floor: 1, room: '101' },
    ];
    const sorted = applyClientMultiSort(
      items,
      [
        { id: 'floor', desc: false },
        { id: 'room', desc: false },
      ],
      {
        floor: (a, b) => a.floor - b.floor,
        room: (a, b) => compareNatural(a.room, b.room),
      },
      (a, b) => a.id - b.id,
    );
    expect(sorted.map((r) => r.room)).toEqual(['101', '102', '1001', '205']);
    expect(areSortStatesEqual([{ id: 'a', desc: false }], [{ id: 'a', desc: false }])).toBe(true);
    expect(getDefaultDescForKind('date')).toBe(true);
    expect(getDefaultDescForKind('text')).toBe(false);
  });
});
