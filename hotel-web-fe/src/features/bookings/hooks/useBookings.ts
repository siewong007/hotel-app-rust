import { useState, useCallback, useMemo } from 'react';
import type { SortingState } from '@tanstack/react-table';
import { BookingWithDetails, Room, BookingBoardView } from '../../../types';
import { useDebouncedValue } from '../../../hooks/useDebouncedValue';
import { useUrlSort } from '../../../hooks/useUrlSort';
import { normalizePage, toPaginationSearchParams } from '../../../utils/pagination';
import { formatLocalDate, addLocalDays } from '../../../utils/date';
import { getDefaultDescForKind, toApiSortParams } from '../../../utils/sorting';
import { useBookingStats, useBookingsPage } from './useBookingQueries';
import { useRooms } from '../../rooms/hooks/useRoomQueries';

export type SortField =
  | 'check_in_date'
  | 'check_out_date'
  | 'guest_name'
  | 'room_number'
  | 'status'
  | 'folio_number'
  | 'invoice_number'
  | 'created_at'
  | 'total_amount'
  | 'balance_due';
export type SortOrder = 'asc' | 'desc';
export type DateFilter = 'all' | 'today' | 'week' | 'month' | 'custom' | 'date_search' | 'calendar_month';

export const BOOKING_SORT_ALLOWED: readonly SortField[] = [
  'check_in_date',
  'check_out_date',
  'room_number',
  'guest_name',
  'status',
  'created_at',
  'total_amount',
  'balance_due',
  'folio_number',
  'invoice_number',
];

export const DEFAULT_BOOKING_SORT: SortingState = [{ id: 'check_in_date', desc: true }];

export const PAGE_SIZE = 50;

export interface BookingStats {
  total: number;
  checked_in: number;
  confirmed: number;
  today_check_ins: number;
}

export function useBookings() {
  const [error, setError] = useState<string | null>(null);
  const [roomOverrides, setRooms] = useState<Room[] | null>(null);

  // Filter & sort state
  const [currentPage, setCurrentPage] = useState(1);
  const handleSortPageReset = useCallback(() => {
    setCurrentPage(1);
  }, []);
  const { sorting, setSorting, resetSorting } = useUrlSort({
    allowed: BOOKING_SORT_ALLOWED,
    defaultSort: DEFAULT_BOOKING_SORT,
    onSortChange: handleSortPageReset,
  });
  const sortField = (sorting[0]?.id as SortField | undefined) ?? 'check_in_date';
  const sortOrder: SortOrder = sorting[0]?.desc ? 'desc' : 'asc';
  const [searchQuery, setSearchQuery] = useState('');
  const [roomNumberFilter, setRoomNumberFilter] = useState('');
  const [paymentMethodFilter, setPaymentMethodFilter] = useState('');
  const [onlineChannelFilter, setOnlineChannelFilter] = useState('');
  const [statusFilter, setStatusFilter] = useState<string>('all');
  const [dateFilter, setDateFilter] = useState<DateFilter>('all');
  const [customStartDate, setCustomStartDate] = useState('');
  const [customEndDate, setCustomEndDate] = useState('');
  const [searchDate, setSearchDate] = useState('');
  const [monthSearch, setMonthSearch] = useState('');
  // The board view is a server-side filter, not a client-side slice over a
  // full-table fetch. It goes into apiParams so the page, the total and the
  // paginator all describe the same set of rows.
  const [boardView, setBoardViewState] = useState<BookingBoardView>('all');
  const debouncedSearchQuery = useDebouncedValue(searchQuery, 700);
  const debouncedRoomNumberFilter = useDebouncedValue(roomNumberFilter, 700);

  const apiParams = useMemo(() => {
    const today = formatLocalDate();
    const addDays = (base: string, n: number) => formatLocalDate(addLocalDays(base, n));

    const params: Record<string, any> = {
      ...toPaginationSearchParams({ page: normalizePage(currentPage), pageSize: PAGE_SIZE }),
      ...toApiSortParams(sorting),
      status: statusFilter,
    };

    if (boardView !== 'all') params.view = boardView;

    if (debouncedSearchQuery.trim()) params.search = debouncedSearchQuery.trim();
    if (debouncedRoomNumberFilter.trim()) params.room_number = debouncedRoomNumberFilter.trim();
    if (paymentMethodFilter.trim()) params.payment_method = paymentMethodFilter.trim();
    if (onlineChannelFilter.trim()) params.online_channel = onlineChannelFilter.trim();
    if (dateFilter === 'today') { params.check_in_from = today; params.check_in_to = today; }
    else if (dateFilter === 'week') { params.check_in_from = today; params.check_in_to = addDays(today, 7); }
    else if (dateFilter === 'month') { params.check_in_from = today; params.check_in_to = addDays(today, 30); }
    else if (dateFilter === 'custom' && customStartDate && customEndDate) { params.check_in_from = customStartDate; params.check_in_to = customEndDate; }
    else if (dateFilter === 'date_search' && searchDate) { params.date_search = searchDate; }
    else if (dateFilter === 'calendar_month' && monthSearch) { params.month_search = `${monthSearch}-01`; }

    return params;
  }, [currentPage, sorting, debouncedSearchQuery, debouncedRoomNumberFilter, paymentMethodFilter, onlineChannelFilter, statusFilter, dateFilter, customStartDate, customEndDate, searchDate, monthSearch, boardView]);

  const bookingsQuery = useBookingsPage(apiParams);
  const roomsQuery = useRooms();
  const statsQuery = useBookingStats();

  const bookings = (bookingsQuery.data?.data ?? []) as BookingWithDetails[];
  const rooms = roomOverrides ?? (roomsQuery.data ?? []);
  const totalBookings = bookingsQuery.data?.total ?? 0;
  const statsData = (statsQuery.data ?? { total: 0, checked_in: 0, confirmed: 0, today_check_ins: 0 }) as BookingStats;
  const loading = bookingsQuery.isPending;
  const queryError = bookingsQuery.error || roomsQuery.error || statsQuery.error;
  const effectiveError = error || (queryError instanceof Error ? queryError.message : null);

  const loadRooms = useCallback(async () => {
    const result = await roomsQuery.refetch();
    if (result.data) setRooms(null);
  }, [roomsQuery]);

  const loadStats = useCallback(async () => {
    await statsQuery.refetch();
  }, [statsQuery]);

  const loadBookings = useCallback(async () => {
    await bookingsQuery.refetch();
  }, [bookingsQuery]);

  const reload = useCallback(async () => {
    await Promise.all([bookingsQuery.refetch(), statsQuery.refetch(), roomsQuery.refetch()]);
  }, [bookingsQuery, statsQuery, roomsQuery]);

  const handleSort = useCallback((field: SortField) => {
    setSorting((prev) => {
      if (prev[0]?.id === field) {
        return [{ id: field, desc: !prev[0].desc }, ...prev.slice(1)];
      }
      const desc = field === 'room_number' || field === 'guest_name' || field === 'status' || field === 'folio_number' || field === 'invoice_number'
        ? false
        : getDefaultDescForKind('date');
      return [{ id: field, desc }];
    });
  }, [setSorting]);

  const clearFilters = useCallback(() => {
    setBoardViewState('all');
    setSearchQuery('');
    setRoomNumberFilter('');
    setPaymentMethodFilter('');
    setOnlineChannelFilter('');
    setStatusFilter('all');
    setDateFilter('all');
    setCustomStartDate('');
    setCustomEndDate('');
    setSearchDate('');
    setMonthSearch('');
    resetSorting();
    setCurrentPage(1);
  }, [resetSorting]);

  const setBoardView = useCallback((value: BookingBoardView) => {
    setBoardViewState(value);
    setCurrentPage(1);
  }, []);

  const handleSearchQueryChange = useCallback((value: string) => {
    setSearchQuery(value);
    setCurrentPage(1);
  }, []);

  const handleRoomNumberFilterChange = useCallback((value: string) => {
    setRoomNumberFilter(value);
    setCurrentPage(1);
  }, []);

  const handlePaymentMethodFilterChange = useCallback((value: string) => {
    setPaymentMethodFilter(value);
    setCurrentPage(1);
  }, []);

  const handleOnlineChannelFilterChange = useCallback((value: string) => {
    setOnlineChannelFilter(value);
    setCurrentPage(1);
  }, []);

  return {
    bookings,
    rooms,
    setRooms,
    loading,
    error: effectiveError,
    setError,
    totalBookings,
    statsData,
    sorting,
    setSorting,
    resetSorting,
    sortField,
    sortOrder,
    searchQuery,
    setSearchQuery: handleSearchQueryChange,
    roomNumberFilter,
    setRoomNumberFilter: handleRoomNumberFilterChange,
    paymentMethodFilter,
    setPaymentMethodFilter: handlePaymentMethodFilterChange,
    onlineChannelFilter,
    setOnlineChannelFilter: handleOnlineChannelFilterChange,
    statusFilter,
    setStatusFilter,
    dateFilter,
    setDateFilter,
    customStartDate,
    setCustomStartDate,
    customEndDate,
    setCustomEndDate,
    searchDate,
    setSearchDate,
    monthSearch,
    setMonthSearch,
    boardView,
    setBoardView,
    currentPage,
    setCurrentPage,
    loadRooms,
    loadStats,
    loadBookings,
    reload,
    handleSort,
    clearFilters,
  };
}
