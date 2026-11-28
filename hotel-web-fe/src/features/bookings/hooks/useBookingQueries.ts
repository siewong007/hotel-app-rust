import { keepPreviousData, useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  BookingsService,
  CompaniesService,
  InvoicesService,
  RatesService,
} from '../../../api';
import { queryStaleTime } from '../../../api/queryConfig';
import { invalidateBookingDependencies } from '../../../api/queryInvalidation';
import { queryKeys } from '../../../api/queryKeys';
import type {
  BookingCreateRequest,
  BookingUpdateRequest,
  CheckInRequest,
} from '../../../types';

type BookingsPageParams = Parameters<typeof BookingsService.getBookingsPage>[0];
type BookingsWithDetailsFilters = Parameters<typeof BookingsService.getBookingsWithDetails>[0];
type BookingListFilters = Parameters<typeof BookingsService.getAllBookings>[0];

export function useBookingsPage(params?: BookingsPageParams, enabled = true) {
  return useQuery({
    queryKey: queryKeys.bookings.page(params),
    queryFn: () => BookingsService.getBookingsPage(params),
    enabled,
    placeholderData: keepPreviousData,
    staleTime: queryStaleTime.short,
  });
}

export function useBookingsWithDetails(filters?: BookingsWithDetailsFilters, enabled = true) {
  return useQuery({
    queryKey: queryKeys.bookings.withDetails(filters),
    queryFn: () => BookingsService.getBookingsWithDetails(filters),
    enabled,
    staleTime: queryStaleTime.short,
  });
}

export function useAllBookings(
  filters?: BookingListFilters,
  enabled = true,
  refetchInterval?: number,
) {
  return useQuery({
    queryKey: queryKeys.bookings.list(filters as BookingsPageParams | undefined),
    queryFn: () => BookingsService.getAllBookings(filters),
    enabled,
    refetchInterval,
    staleTime: queryStaleTime.short,
  });
}

// Live-view bookings only (checked_in/auto_checked_in/confirmed/pending).
// Use this instead of useAllBookings() when historical rows aren't needed.
export function useActiveBookings(enabled = true, refetchInterval?: number) {
  return useQuery({
    queryKey: queryKeys.bookings.active(),
    queryFn: () => BookingsService.getActiveBookings(),
    enabled,
    refetchInterval,
    staleTime: queryStaleTime.short,
  });
}

/**
 * The bookings board's operational figures.
 *
 * `queryStaleTime.short` matches the list it sits above, so the cards and the
 * rows refresh together rather than one lagging the other after a mutation.
 */
export function useBookingBoardSummary(enabled = true) {
  return useQuery({
    queryKey: queryKeys.bookings.boardSummary(),
    queryFn: () => BookingsService.getBookingBoardSummary(),
    enabled,
    staleTime: queryStaleTime.short,
  });
}

export function useBookingStats(enabled = true) {
  return useQuery({
    queryKey: queryKeys.bookings.stats(),
    queryFn: () => BookingsService.getBookingStats(),
    enabled,
    staleTime: queryStaleTime.standard,
  });
}

const NUMERIC_ID_PATTERN = /^\d+$/;

export function useBooking(id?: string | number | null, enabled = true) {
  const normalizedId = id == null ? '' : String(id).trim();
  const isValidId = NUMERIC_ID_PATTERN.test(normalizedId);
  return useQuery({
    queryKey: queryKeys.bookings.detail(normalizedId),
    queryFn: () => BookingsService.getBookingById(normalizedId),
    enabled: enabled && isValidId,
    staleTime: queryStaleTime.short,
  });
}

export function useBookingTimeline(id?: string | number | null, enabled = true) {
  const normalizedId = id == null ? '' : String(id).trim();
  const isValidId = NUMERIC_ID_PATTERN.test(normalizedId);
  return useQuery({
    queryKey: queryKeys.bookings.timeline(normalizedId),
    queryFn: () => BookingsService.getBookingTimeline(normalizedId),
    enabled: enabled && isValidId,
    staleTime: queryStaleTime.short,
  });
}

export function usePaymentWorkflowSummary(id?: string | number | null, enabled = true) {
  return useQuery({
    queryKey: queryKeys.bookings.paymentWorkflow(id ?? ''),
    queryFn: () => InvoicesService.getPaymentWorkflowSummary(id as string | number),
    enabled: enabled && id != null && id !== '',
    staleTime: queryStaleTime.realtime,
  });
}

export function useRateCodes(enabled = true) {
  return useQuery({
    queryKey: queryKeys.rates.rateCodes(),
    queryFn: () => RatesService.getRateCodes(),
    enabled,
    staleTime: queryStaleTime.static,
  });
}

export function useMarketCodes(enabled = true) {
  return useQuery({
    queryKey: queryKeys.rates.marketCodes(),
    queryFn: () => RatesService.getMarketCodes(),
    enabled,
    staleTime: queryStaleTime.static,
  });
}

export function useActiveCompanies(enabled = true) {
  const params = { is_active: true };
  return useQuery({
    queryKey: queryKeys.companies.list(params),
    queryFn: () => CompaniesService.getCompanies(params),
    enabled,
    staleTime: queryStaleTime.long,
  });
}

export function useCreateBooking() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (data: BookingCreateRequest) => BookingsService.createBooking(data),
    onSuccess: (booking) => {
      queryClient.setQueryData(queryKeys.bookings.detail(booking.id), booking);
      invalidateBookingDependencies(queryClient);
    },
  });
}

export function useUpdateBooking() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({ bookingId, data }: { bookingId: string | number; data: BookingUpdateRequest | Record<string, unknown> }) =>
      BookingsService.updateBooking(String(bookingId), data as BookingUpdateRequest),
    onSuccess: (booking, variables) => {
      queryClient.setQueryData(queryKeys.bookings.detail(variables.bookingId), booking);
      queryClient.invalidateQueries({ queryKey: queryKeys.bookings.detail(variables.bookingId) });
      queryClient.invalidateQueries({ queryKey: queryKeys.bookings.timeline(variables.bookingId) });
      queryClient.invalidateQueries({ queryKey: queryKeys.bookings.paymentWorkflow(variables.bookingId) });
      queryClient.invalidateQueries({ queryKey: queryKeys.invoices.preview(variables.bookingId) });
      invalidateBookingDependencies(queryClient);
    },
  });
}

export function useCheckInGuestMutation() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({ bookingId, data }: { bookingId: string | number; data?: CheckInRequest }) =>
      BookingsService.checkInGuest(String(bookingId), data),
    onSuccess: (booking, variables) => {
      queryClient.setQueryData(queryKeys.bookings.detail(variables.bookingId), booking);
      queryClient.invalidateQueries({ queryKey: queryKeys.bookings.detail(variables.bookingId) });
      queryClient.invalidateQueries({ queryKey: queryKeys.bookings.timeline(variables.bookingId) });
      queryClient.invalidateQueries({ queryKey: queryKeys.invoices.preview(variables.bookingId) });
      invalidateBookingDependencies(queryClient);
    },
  });
}

export function useReactivateBookingMutation() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (bookingId: string | number) => BookingsService.reactivateBooking(String(bookingId)),
    onSuccess: (booking, bookingId) => {
      queryClient.setQueryData(queryKeys.bookings.detail(bookingId), booking);
      queryClient.invalidateQueries({ queryKey: queryKeys.bookings.detail(bookingId) });
      queryClient.invalidateQueries({ queryKey: queryKeys.bookings.timeline(bookingId) });
      invalidateBookingDependencies(queryClient);
    },
  });
}

export function useRecordPaymentMutation() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (data: Parameters<typeof InvoicesService.recordPayment>[0]) => InvoicesService.recordPayment(data),
    onSuccess: (_, variables) => {
      queryClient.invalidateQueries({ queryKey: queryKeys.bookings.detail(variables.booking_id) });
      queryClient.invalidateQueries({ queryKey: queryKeys.bookings.paymentWorkflow(variables.booking_id) });
      queryClient.invalidateQueries({ queryKey: queryKeys.invoices.preview(variables.booking_id) });
      invalidateBookingDependencies(queryClient);
    },
  });
}

export function useMarkBookingComplimentaryMutation() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({
      bookingId,
      reason,
      startDate,
      endDate,
    }: {
      bookingId: string | number;
      reason?: string;
      startDate?: string;
      endDate?: string;
    }) => BookingsService.markBookingComplimentary(String(bookingId), reason, startDate, endDate),
    onSuccess: (_, variables) => {
      queryClient.invalidateQueries({ queryKey: queryKeys.bookings.detail(variables.bookingId) });
      queryClient.invalidateQueries({ queryKey: queryKeys.invoices.preview(variables.bookingId) });
      queryClient.invalidateQueries({ queryKey: queryKeys.guests.all });
      invalidateBookingDependencies(queryClient);
    },
  });
}

export function useBookingWorkflowFetcher() {
  const queryClient = useQueryClient();
  return (bookingId: string | number) =>
    Promise.all([
      queryClient.ensureQueryData({
        queryKey: queryKeys.bookings.paymentWorkflow(bookingId),
        queryFn: () => InvoicesService.getPaymentWorkflowSummary(bookingId),
        staleTime: queryStaleTime.realtime,
      }),
      queryClient.ensureQueryData({
        queryKey: queryKeys.bookings.timeline(bookingId),
        queryFn: () => BookingsService.getBookingTimeline(bookingId),
        staleTime: queryStaleTime.short,
      }),
    ]);
}
