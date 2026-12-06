import { addLocalDays, formatLocalDate, parseLocalDate } from '../../../utils/date';
import { isErpWasmReady } from '../../../wasm/erpWasmRuntime';
import { layout_reservation_timeline_json } from '../../../wasm/core-pkg/hotel_erp_core_wasm';

export interface TimelineLayoutRoomInput {
  id: string;
  roomNumber: string;
  status?: string;
  reservedStartDate?: string;
  reservedEndDate?: string;
}

export interface TimelineLayoutBookingInput {
  id: string;
  roomId: string;
  roomNumber?: string;
  checkInDate: string;
  checkOutDate: string;
  status: string;
}

export interface TimelineLayoutBar {
  id: string;
  startCol: number;
  endCol: number;
  lane: number;
  isSynthetic: boolean;
}

export interface TimelineSyntheticEntry {
  id: string;
  roomId: string;
  checkInDate: string;
  checkOutDate: string;
  status: string;
}

export interface TimelineRoomPackResult {
  laneCount: number;
  bars: TimelineLayoutBar[];
}

export interface TimelineLayoutResult {
  syntheticBookings: TimelineSyntheticEntry[];
  roomLayoutsById: Map<string, TimelineRoomPackResult>;
  agenda: {
    arrivingIds: string[];
    departingIds: string[];
    stayingIds: string[];
    vacantRoomIds: string[];
  };
}

interface RawWasmTimelineOutput {
  syntheticBookings: Array<{
    id: string;
    roomId: string;
    checkInDate: string;
    checkOutDate: string;
    status: string;
  }>;
  roomLayouts: Array<{
    roomId: string;
    laneCount: number;
    bars: Array<{
      id: string;
      startCol: number;
      endCol: number;
      lane: number;
      isSynthetic: boolean;
    }>;
  }>;
  agenda: {
    arrivingIds: string[];
    departingIds: string[];
    stayingIds: string[];
    vacantRoomIds: string[];
  };
}

const isTerminalHiddenStatus = (status: string): boolean =>
  status === 'checked_out' || status === 'voided';

const isInHouseStatus = (status: string): boolean =>
  status === 'checked_in' || status === 'auto_checked_in' || status === 'occupied';

const dayDiff = (start: Date, ymd: string): number => {
  const target = parseLocalDate(ymd);
  target.setHours(0, 0, 0, 0);
  return Math.round((target.getTime() - start.getTime()) / 86_400_000);
};

const compareRoomNumbers = (a: string, b: string): number =>
  a.localeCompare(b, undefined, { numeric: true });

function layoutReservationTimelineJsFallback(params: {
  rooms: TimelineLayoutRoomInput[];
  bookings: TimelineLayoutBookingInput[];
  startDate: Date;
  daysToShow: number;
}): TimelineLayoutResult {
  const { rooms, bookings, startDate, daysToShow } = params;
  const clampedDays = Math.max(1, daysToShow);
  const start = new Date(startDate);
  start.setHours(0, 0, 0, 0);
  const startYmd = formatLocalDate(start);
  const endYmd = formatLocalDate(addLocalDays(start, clampedDays));

  const roomNumberById = new Map<string, string>();
  for (const r of rooms) roomNumberById.set(r.id, r.roomNumber);

  const byRoom = new Map<
    string,
    Array<{
      id: string;
      roomId: string;
      roomNumber: string;
      status: string;
      ciCol: number;
      coCol: number;
      isSynthetic: boolean;
    }>
  >();
  const roomsWithBookings = new Set<string>();

  for (const b of bookings) {
    if (isTerminalHiddenStatus(b.status)) continue;
    const ciCol = dayDiff(start, b.checkInDate);
    const coCol = dayDiff(start, b.checkOutDate);
    const isCheckedIn = b.status === 'checked_in' || b.status === 'auto_checked_in';
    const overlapsWindow = ciCol <= clampedDays && coCol >= 0;
    if (!isCheckedIn && !overlapsWindow) continue;

    roomsWithBookings.add(b.roomId);
    const roomNum = roomNumberById.get(b.roomId) ?? b.roomNumber ?? '';
    let list = byRoom.get(b.roomId);
    if (!list) {
      list = [];
      byRoom.set(b.roomId, list);
    }
    list.push({
      id: b.id,
      roomId: b.roomId,
      roomNumber: roomNum,
      status: b.status,
      ciCol,
      coCol,
      isSynthetic: false,
    });
  }

  const syntheticBookings: TimelineSyntheticEntry[] = [];
  for (const r of rooms) {
    if (roomsWithBookings.has(r.id)) continue;
    if (r.status === 'occupied' || r.status === 'checked_in') {
      const checkInDate = r.reservedStartDate || startYmd;
      const checkOutDate = r.reservedEndDate || endYmd;
      const id = `synthetic-${r.id}`;
      syntheticBookings.push({
        id,
        roomId: r.id,
        checkInDate,
        checkOutDate,
        status: r.status,
      });
      let list = byRoom.get(r.id);
      if (!list) {
        list = [];
        byRoom.set(r.id, list);
      }
      list.push({
        id,
        roomId: r.id,
        roomNumber: r.roomNumber,
        status: r.status,
        ciCol: dayDiff(start, checkInDate),
        coCol: dayDiff(start, checkOutDate),
        isSynthetic: true,
      });
    }
  }

  const arriving: Array<{ id: string; roomNumber: string }> = [];
  const departing: Array<{ id: string; roomNumber: string }> = [];
  const staying: Array<{ id: string; roomNumber: string }> = [];
  const occupiedRoomIds = new Set<string>();
  const roomLayoutsById = new Map<string, TimelineRoomPackResult>();

  for (const r of rooms) {
    const entries = byRoom.get(r.id);
    if (!entries || entries.length === 0) {
      roomLayoutsById.set(r.id, { laneCount: 1, bars: [] });
      continue;
    }

    const visible: TimelineLayoutBar[] = [];
    for (const entry of entries) {
      const occupies = isInHouseStatus(entry.status) || (entry.ciCol <= 0 && 0 < entry.coCol);
      if (occupies) occupiedRoomIds.add(entry.roomId);
      if (entry.ciCol === 0) arriving.push({ id: entry.id, roomNumber: entry.roomNumber });
      else if (entry.coCol === 0) departing.push({ id: entry.id, roomNumber: entry.roomNumber });
      else if (occupies) staying.push({ id: entry.id, roomNumber: entry.roomNumber });

      const startCol = Math.max(0, entry.ciCol);
      let endCol = Math.min(clampedDays, entry.coCol);
      if (endCol <= startCol) endCol = Math.min(clampedDays, startCol + 1);
      if (endCol - startCol > 0) {
        visible.push({
          id: entry.id,
          startCol,
          endCol,
          lane: 0,
          isSynthetic: entry.isSynthetic,
        });
      }
    }

    visible.sort((a, b) => {
      if (a.startCol !== b.startCol) return a.startCol - b.startCol;
      if (a.endCol !== b.endCol) return b.endCol - a.endCol;
      return a.id.localeCompare(b.id);
    });

    const laneEnds: number[] = [];
    for (const bar of visible) {
      let lane = laneEnds.findIndex((endCol) => bar.startCol >= endCol);
      if (lane === -1) {
        lane = laneEnds.length;
        laneEnds.push(bar.endCol);
      } else {
        laneEnds[lane] = bar.endCol;
      }
      bar.lane = lane;
    }

    roomLayoutsById.set(r.id, {
      laneCount: Math.max(laneEnds.length, 1),
      bars: visible,
    });
  }

  arriving.sort((a, b) => compareRoomNumbers(a.roomNumber, b.roomNumber));
  departing.sort((a, b) => compareRoomNumbers(a.roomNumber, b.roomNumber));
  staying.sort((a, b) => compareRoomNumbers(a.roomNumber, b.roomNumber));

  return {
    syntheticBookings,
    roomLayoutsById,
    agenda: {
      arrivingIds: arriving.map((x) => x.id),
      departingIds: departing.map((x) => x.id),
      stayingIds: staying.map((x) => x.id),
      vacantRoomIds: rooms.filter((r) => !occupiedRoomIds.has(r.id)).map((r) => r.id),
    },
  };
}

/**
 * Single O(R + B log B) timeline layout & sweep-line interval packer backed by
 * `hotel-erp-wasm` when ready, with a pure-JS fallback.
 */
export function layoutReservationTimeline(params: {
  rooms: TimelineLayoutRoomInput[];
  bookings: TimelineLayoutBookingInput[];
  startDate: Date;
  daysToShow: number;
}): TimelineLayoutResult {
  const { rooms, bookings, startDate, daysToShow } = params;
  if (isErpWasmReady()) {
    try {
      const startYmd = formatLocalDate(startDate);
      const outJson = layout_reservation_timeline_json(
        JSON.stringify({
          rooms,
          bookings,
          startDateYmd: startYmd,
          daysToShow,
        }),
      );
      const parsed = JSON.parse(outJson) as RawWasmTimelineOutput;
      const roomLayoutsById = new Map<string, TimelineRoomPackResult>();
      for (const rl of parsed.roomLayouts) {
        roomLayoutsById.set(rl.roomId, {
          laneCount: rl.laneCount,
          bars: rl.bars,
        });
      }
      return {
        syntheticBookings: parsed.syntheticBookings,
        roomLayoutsById,
        agenda: parsed.agenda,
      };
    } catch {
      // Fall through to pure-JS implementation if payload parsing fails.
    }
  }

  return layoutReservationTimelineJsFallback(params);
}
