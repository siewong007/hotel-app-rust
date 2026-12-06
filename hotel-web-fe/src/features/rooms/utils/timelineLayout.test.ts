import { afterEach, beforeAll, describe, expect, it } from 'vitest';
import { readWasmBinary } from '../../../test/loadWasm';
import {
  initErpWasmSync,
  isErpWasmReady,
  resetErpWasmForTests,
} from '../../../wasm/erpWasmRuntime';
import {
  layoutReservationTimeline,
  type TimelineLayoutBookingInput,
  type TimelineLayoutRoomInput,
} from './timelineLayout';

describe('Wave 2 Phase D RoomReservationTimeline sweep-line WASM kernel', () => {
  let wasmBytes: Uint8Array<ArrayBuffer>;

  beforeAll(() => {
    wasmBytes = readWasmBinary('src/wasm/core-pkg/hotel_erp_core_wasm_bg.wasm');
  });

  afterEach(() => {
    resetErpWasmForTests();
  });

  it('matches JS fallback across overlapping lanes, clipped ranges, terminal filters, and synthetic holds', () => {
    const startDate = new Date(2026, 9, 10); // 2026-10-10
    const rooms: TimelineLayoutRoomInput[] = [
      { id: '1', roomNumber: '101', status: 'available' },
      { id: '2', roomNumber: '102', status: 'occupied' },
      { id: '3', roomNumber: '20', status: 'available' },
    ];
    const bookings: TimelineLayoutBookingInput[] = [
      // Room 101: arriving today (2026-10-10)
      {
        id: '10',
        roomId: '1',
        roomNumber: '101',
        checkInDate: '2026-10-10',
        checkOutDate: '2026-10-13',
        status: 'confirmed',
      },
      // Room 101: overlapping booking starting 2026-10-11 -> lane 1
      {
        id: '11',
        roomId: '1',
        roomNumber: '101',
        checkInDate: '2026-10-11',
        checkOutDate: '2026-10-14',
        status: 'reserved',
      },
      // Room 101: non-overlapping later booking 2026-10-13..2026-10-16 -> reuses lane 0
      {
        id: '12',
        roomId: '1',
        roomNumber: '101',
        checkInDate: '2026-10-13',
        checkOutDate: '2026-10-16',
        status: 'confirmed',
      },
      // Room 101: hidden checked_out booking
      {
        id: '13',
        roomId: '1',
        roomNumber: '101',
        checkInDate: '2026-10-10',
        checkOutDate: '2026-10-12',
        status: 'checked_out',
      },
      // Room 20: departing today
      {
        id: '20',
        roomId: '3',
        roomNumber: '20',
        checkInDate: '2026-10-08',
        checkOutDate: '2026-10-10',
        status: 'checked_in',
      },
    ];

    resetErpWasmForTests();
    const jsOut = layoutReservationTimeline({ rooms, bookings, startDate, daysToShow: 14 });

    initErpWasmSync(wasmBytes);
    expect(isErpWasmReady()).toBe(true);
    const wasmOut = layoutReservationTimeline({ rooms, bookings, startDate, daysToShow: 14 });

    expect(wasmOut.syntheticBookings).toEqual(jsOut.syntheticBookings);
    expect(wasmOut.agenda).toEqual(jsOut.agenda);
    for (const r of rooms) {
      expect(wasmOut.roomLayoutsById.get(r.id)).toEqual(jsOut.roomLayoutsById.get(r.id));
    }

    const r1Layout = wasmOut.roomLayoutsById.get('1');
    expect(r1Layout?.laneCount).toBe(2);
    expect(r1Layout?.bars.find((b) => b.id === '10')?.lane).toBe(0);
    expect(r1Layout?.bars.find((b) => b.id === '11')?.lane).toBe(1);
    expect(r1Layout?.bars.find((b) => b.id === '12')?.lane).toBe(0);
    expect(wasmOut.syntheticBookings.map((s) => s.id)).toEqual(['synthetic-2']);
  });

  it('packs 150 rooms x 2,000 bookings quickly in WASM', () => {
    const startDate = new Date(2026, 9, 1); // 2026-10-01
    const rooms: TimelineLayoutRoomInput[] = Array.from({ length: 150 }, (_, i) => ({
      id: String(i + 1),
      roomNumber: String(100 + i),
      status: 'available',
    }));
    const bookings: TimelineLayoutBookingInput[] = Array.from({ length: 2000 }, (_, i) => {
      const ciDay = (i % 14) + 1;
      const coDay = ciDay + 2 + (i % 3);
      return {
        id: String(i + 1),
        roomId: String((i % 150) + 1),
        checkInDate: `2026-10-${String(ciDay).padStart(2, '0')}`,
        checkOutDate: `2026-10-${String(coDay).padStart(2, '0')}`,
        status: 'confirmed',
      };
    });

    initErpWasmSync(wasmBytes);
    const t0 = performance.now();
    const out = layoutReservationTimeline({ rooms, bookings, startDate, daysToShow: 14 });
    const elapsedMs = performance.now() - t0;

    expect(out.roomLayoutsById.size).toBe(150);
    expect(elapsedMs).toBeLessThan(500);
  });
});
