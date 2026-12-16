import { useCallback, useMemo, useState } from 'react';
import type { SortingState } from '@tanstack/react-table';

import type { BookingWithDetails, Room } from '../../../types';
import type { RoomStatusType } from '../config';
import { getStatusAccentColor, getStatusPriority } from '../config';
import { deriveRoomStatusInfo } from '../utils/roomManagementUtils';
import { getHotelSetting } from '../../../utils/hotelSettings';
import { useTranslation } from '../../../i18n/useTranslation';
import { useUrlSort } from '../../../hooks/useUrlSort';
import { applyClientMultiSort, compareNatural } from '../../../utils/sorting';

export const ROOM_SORT_ALLOWED = [
  'attention',
  'room_number',
  'floor',
  'status',
  'room_type',
  'rate',
  'wing',
] as const;

export const DEFAULT_ROOM_SORT: SortingState = [{ id: 'room_number', desc: false }];

// Display status is DERIVED here, not stored: computedStatus fuses
// room.status (the backend column) with today's bookings and the configured
// check-in time, so it can legitimately differ from what the database says —
// e.g. a clean room reads 'reserved' once check-in time passes on arrival day.
export interface RoomManagementStatusInfo {
  computedStatus: RoomStatusType;
  booking: BookingWithDetails | undefined;
  reservedBooking: BookingWithDetails | undefined;
  hasCheckedInBooking: boolean;
  hasReservationForToday: boolean;
  hasFutureReservation: boolean;
  futureCheckInDate: Date | null;
  isOccupied: boolean;
  isReserved: boolean;
  isReservedToday: boolean;
  /** The reservation holds the room but its payment is outstanding or awaiting confirmation. */
  isAwaitingPayment: boolean;
  /** Reserved for today and payable state allows check-in (confirmed/pending only). */
  canCheckInReservation: boolean;
  isComplimentary: boolean;
}

export interface RoomFilterOption {
  value: RoomStatusType | 'all';
  label: string;
  count: number;
  color: string;
}

export interface RoomAttributeFilters {
  smoking: boolean;
  daily: boolean;
  nodaily: boolean;
}

interface UseRoomManagementFiltersParams {
  rooms: Room[];
  roomBookings: Map<string, BookingWithDetails>;
  reservedBookings: Map<string, BookingWithDetails>;
}

export function useRoomManagementFilters({
  rooms,
  roomBookings,
  reservedBookings,
}: UseRoomManagementFiltersParams) {
  const { t } = useTranslation('rooms');
  const [roomStatusFilter, setRoomStatusFilter] = useState<RoomStatusType | 'all'>('all');
  const [attrFilters, setAttrFilters] = useState<RoomAttributeFilters>({
    smoking: false,
    daily: false,
    nodaily: false,
  });
  const [floorFilter, setFloorFilter] = useState<number | 'all'>('all');
  const [wingFilter, setWingFilter] = useState<string>('all');
  const [roomSearch, setRoomSearch] = useState('');
  const {
    sorting,
    setSorting,
    resetSorting,
    isDefault: isDefaultSort,
  } = useUrlSort({
    allowed: ROOM_SORT_ALLOWED,
    defaultSort: DEFAULT_ROOM_SORT,
  });
  const prioritySort = sorting[0]?.id === 'attention';
  const togglePrioritySort = useCallback(() => {
    setSorting((prev) =>
      prev[0]?.id === 'attention'
        ? DEFAULT_ROOM_SORT
        : [
            { id: 'attention', desc: false },
            { id: 'room_number', desc: false },
          ],
    );
  }, [setSorting]);

  const floors = useMemo(() => (
    Array.from(new Set(rooms.map((r) => r.floor).filter((f): f is number => f != null)))
      .sort((a, b) => a - b)
  ), [rooms]);

  const wings = useMemo(() => (
    Array.from(
      new Set(
        rooms
          .map((r) => (r as Room & { wing?: string | null }).wing?.trim() ?? '')
          .filter((w) => w.length > 0),
      ),
    ).sort((a, b) => a.localeCompare(b))
  ), [rooms]);

  // Derive every room's status info once per data change. This also hoists the
  // new-reservation-time setting read out of deriveRoomStatusInfo — the default
  // reads localStorage on every call, so calling it per room per render was O(rooms).
  const statusInfoByRoom = useMemo(() => {
    const visibleFrom = getHotelSetting('new_reservation_visible_time');
    const map = new Map<string, RoomManagementStatusInfo>();
    for (const room of rooms) {
      map.set(room.id, deriveRoomStatusInfo({
        room,
        booking: roomBookings.get(room.id),
        reservedBooking: reservedBookings.get(room.id),
        visibleFrom,
      }) as RoomManagementStatusInfo);
    }
    return map;
  }, [rooms, roomBookings, reservedBookings]);

  const getRoomStatusInfo = useCallback((room: Room): RoomManagementStatusInfo => {
    return statusInfoByRoom.get(room.id)
      ?? deriveRoomStatusInfo({ room, booking: undefined, reservedBooking: undefined }) as RoomManagementStatusInfo;
  }, [statusInfoByRoom]);

  const toggleAttrFilter = useCallback((key: keyof RoomAttributeFilters) => {
    setAttrFilters((current) => ({ ...current, [key]: !current[key] }));
  }, []);

  const {
    availableCount,
    occupiedCount,
    reservedCount,
    dirtyCount,
    maintenanceCount,
    occupancyRate,
    smokingCount,
    dailyCleaningCount,
    noCleaningCount,
    filteredRooms,
  } = useMemo(() => {
    let available = 0;
    let occupied = 0;
    let reserved = 0;
    let dirty = 0;
    let maintenance = 0;
    let smoking = 0;
    let dailyCleaning = 0;
    let noCleaning = 0;

    const filtered: Room[] = [];
    const search = roomSearch.trim().toLowerCase();

    for (const room of rooms) {
      const info = statusInfoByRoom.get(room.id);
      if (!info) continue;

      switch (info.computedStatus) {
        case 'available':
          available += 1;
          break;
        case 'occupied':
          occupied += 1;
          break;
        case 'reserved':
          reserved += 1;
          break;
        case 'dirty':
        case 'reserved_dirty':
          dirty += 1;
          break;
        case 'maintenance':
          maintenance += 1;
          break;
        default:
          break;
      }

      if (room.is_smoking) smoking += 1;
      if (info.computedStatus === 'occupied' && info.booking?.cleaning_preference === true) {
        dailyCleaning += 1;
      }
      if (info.computedStatus === 'occupied' && info.booking?.cleaning_preference === false) {
        noCleaning += 1;
      }

      // The Dirty filter covers reserved_dirty too — the header count lumps
      // them together and there is no separate Res-Dirty filter option.
      const matchesStatus = roomStatusFilter === 'all'
        || info.computedStatus === roomStatusFilter
        || (roomStatusFilter === 'dirty' && info.computedStatus === 'reserved_dirty');
      if (!matchesStatus) {
        continue;
      }
      if (attrFilters.smoking && !room.is_smoking) {
        continue;
      }
      if (attrFilters.daily || attrFilters.nodaily) {
        const cleaningPreference = info.computedStatus === 'occupied'
          ? info.booking?.cleaning_preference
          : undefined;
        if (attrFilters.daily && cleaningPreference !== true) {
          continue;
        }
        if (attrFilters.nodaily && cleaningPreference !== false) {
          continue;
        }
      }
      if (floorFilter !== 'all' && room.floor !== floorFilter) {
        continue;
      }
      if (
        wingFilter !== 'all' &&
        ((room as Room & { wing?: string | null }).wing?.trim() ?? '') !== wingFilter
      ) {
        continue;
      }
      if (search) {
        const haystack = [
          room.room_number,
          room.room_type,
          info.booking?.guest_name,
          info.booking?.folio_number,
          info.booking?.booking_number,
          info.booking?.company_name,
          info.reservedBooking?.guest_name,
          info.reservedBooking?.folio_number,
          info.reservedBooking?.booking_number,
          info.reservedBooking?.company_name,
        ];
        if (!haystack.some((value) => value && value.toLowerCase().includes(search))) {
          continue;
        }
      }

      filtered.push(room);
    }

    const sorted = applyClientMultiSort(
      filtered,
      sorting,
      {
        attention: (a, b) => {
          const pa = getStatusPriority(statusInfoByRoom.get(a.id)?.computedStatus ?? 'available');
          const pb = getStatusPriority(statusInfoByRoom.get(b.id)?.computedStatus ?? 'available');
          return pa - pb;
        },
        room_number: (a, b) => compareNatural(a.room_number, b.room_number),
        floor: (a, b) =>
          (a.floor ?? Number.MAX_SAFE_INTEGER) - (b.floor ?? Number.MAX_SAFE_INTEGER),
        status: (a, b) =>
          compareNatural(
            statusInfoByRoom.get(a.id)?.computedStatus ?? 'available',
            statusInfoByRoom.get(b.id)?.computedStatus ?? 'available',
          ),
        room_type: (a, b) => compareNatural(a.room_type, b.room_type),
        rate: (a, b) => {
          const ra = Number((a as Room & { custom_price?: number | string }).custom_price ?? a.price_per_night ?? 0);
          const rb = Number((b as Room & { custom_price?: number | string }).custom_price ?? b.price_per_night ?? 0);
          return ra - rb;
        },
        wing: (a, b) =>
          compareNatural(
            (a as Room & { wing?: string | null }).wing ?? '',
            (b as Room & { wing?: string | null }).wing ?? '',
          ),
      },
      (a, b) => compareNatural(a.room_number, b.room_number),
    );

    return {
      availableCount: available,
      occupiedCount: occupied,
      reservedCount: reserved,
      dirtyCount: dirty,
      maintenanceCount: maintenance,
      occupancyRate: rooms.length > 0 ? Math.round((occupied / rooms.length) * 100) : 0,
      smokingCount: smoking,
      dailyCleaningCount: dailyCleaning,
      noCleaningCount: noCleaning,
      filteredRooms: sorted,
    };
  }, [attrFilters, floorFilter, roomSearch, roomStatusFilter, rooms, sorting, statusInfoByRoom, wingFilter]);

  const filterOptions = useMemo<RoomFilterOption[]>(() => ([
    { value: 'all' as const, label: t('filters.all'), count: rooms.length, color: 'transparent' },
    ...([
      { value: 'occupied', label: t('filters.occupied'), count: occupiedCount },
      { value: 'available', label: t('filters.vacant'), count: availableCount },
      { value: 'reserved', label: t('filters.reserved'), count: reservedCount },
      { value: 'dirty', label: t('filters.dirty'), count: dirtyCount },
      { value: 'maintenance', label: t('filters.maintenance'), count: maintenanceCount },
    ] as { value: RoomStatusType; label: string; count: number }[]).map((option) => ({
      ...option,
      color: getStatusAccentColor(option.value),
    })),
  ]), [availableCount, dirtyCount, maintenanceCount, occupiedCount, reservedCount, rooms.length, t]);

  return {
    roomStatusFilter,
    setRoomStatusFilter,
    attrFilters,
    toggleAttrFilter,
    floorFilter,
    setFloorFilter,
    wings,
    wingFilter,
    setWingFilter,
    roomSearch,
    setRoomSearch,
    sorting,
    setSorting,
    resetSorting,
    isDefaultSort,
    prioritySort,
    togglePrioritySort,
    floors,
    getRoomStatusInfo,
    availableCount,
    occupiedCount,
    reservedCount,
    dirtyCount,
    maintenanceCount,
    occupancyRate,
    smokingCount,
    dailyCleaningCount,
    noCleaningCount,
    filteredRooms,
    filterOptions,
  };
}
