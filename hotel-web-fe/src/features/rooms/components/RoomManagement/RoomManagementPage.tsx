import React, { useState, useEffect, useCallback, useMemo } from 'react';
import { useNavigate, useSearchParams } from '../../../../router';
import {
  Box,
  Typography,
  Chip,
  Button,
  Dialog,
  DialogTitle,
  DialogContent,
  DialogActions,
  Alert,
  Paper,
  Skeleton,
  Stack,
  Checkbox,
  FormControl,
  InputLabel,
  Select,
  MenuItem,
  TextField,
} from '@mui/material';
import { alpha, useTheme } from '@mui/material/styles';
import {
  CheckCircle as CheckCircleIcon,
  Person as PersonIcon,
  PersonAdd as PersonAddIcon,
  Login as LoginIcon,
  Logout as LogoutIcon,
  History as HistoryIcon,
  Settings as SettingsIcon,
  CardGiftcard as GiftIcon,
  CalendarMonth as CalendarIcon,
  Update as ExtendIcon,
  SwapHoriz as SwapIcon,
  Notes as NotesIcon,
  AutoAwesome as SparkleIcon,
  Build as BuildIcon,
} from '@mui/icons-material';
import { BookingsService, RoomsService } from '../../../../api';
import type { BulkRoomStatusResult, RoomExtended } from '../../../../api/rooms.service';
import { errorMessage } from '../../../../utils/errorMessage';
import { useAuth } from '../../../../auth/AuthContext';

import { Room, Guest, Booking, BookingWithDetails, RoomHistory, RoomStatusUpdateInput } from '../../../../types';
import { useCurrency } from '../../../../hooks/useCurrency';
import {
  useBookingNotes,
  useGuestCreditsWorkflow,
  useReservedCheckInWorkflow,
  useRoomData,
  useRoomManagementFilters,
  useRoomNotes,
  useUpcomingBookingsDialog,
  DEFAULT_ROOM_SORT,
} from '../../hooks';
import { getHotelSettings } from '../../../../utils/hotelSettings';
import { formatLocalDate, parseLocalDate } from '../../../../utils/date';
import { useTranslation } from '../../../../i18n/useTranslation';
import { intlTag } from '../../../../i18n/format';
import { isGreaterMoney, isLessMoney, subtractMoney, toMoneyNumber } from '../../../../utils/money';
import { isAwaitingPaymentBookingStatus } from '../../../../constants/booking.constants';
import CheckoutInvoiceModals from '../../../invoices/components/CheckoutInvoiceModals';
import { useCheckoutFlow } from '../../../invoices/hooks/useCheckoutFlow';
import UnifiedBookingModal, { BookingType } from '../UnifiedBooking/UnifiedBookingModal';
import UpdateCheckoutDateDialog from '../UpdateCheckoutDateDialog';
import RoomStatusUpdateDialog from '../../../housekeeping/components/RoomStatusUpdateDialog';
import { ApiNotificationSeverity, emitApiNotification } from '../../../../utils/apiNotifications';
import { RoomAction, MenuLayout, RoomMenuAnchor } from './types';
import { getLocalizedStatusLabel, getLocalizedStatusShortLabel, type RoomStatusType } from '../../config';
import RoomNotesDialog from './components/RoomNotesDialog';
import RoomDetailsDialog from './components/RoomDetailsDialog';
import RoomHistoryDialog from './components/RoomHistoryDialog';
import BookingNotesDialog from './components/BookingNotesDialog';
import MarkComplimentaryDialog from './components/MarkComplimentaryDialog';
import UpcomingBookingsDialog from './components/UpcomingBookingsDialog';
import ChangeRoomDialog from './components/ChangeRoomDialog';
import ReservedCheckInDialog from './components/ReservedCheckInDialog';
import { getRoomCardFill } from './roomCardPresentation';
import GuestDetailsDialog from './components/GuestDetailsDialog';
import RoomManagementHeader from './components/RoomManagementHeader';
import RoomCard from './components/RoomCard';
import RoomContextMenu from './components/RoomContextMenu';
import RoomBlocksPanel from './components/RoomBlocksPanel';
import RoomBlockModal from './components/RoomBlockModal';

const DAY_MS = 24 * 60 * 60 * 1000;

const getDateOnly = (value?: string) => (value || '').split('T')[0];

const formatReviewDate = (value?: string) => {
  const dateOnly = getDateOnly(value);
  if (!dateOnly) return '-';
  return parseLocalDate(dateOnly).toLocaleDateString(intlTag(), {
    weekday: 'short',
    month: 'short',
    day: 'numeric',
  });
};

const getOverdueDays = (checkOutDate: string, todayIso: string) => {
  const checkOut = parseLocalDate(getDateOnly(checkOutDate));
  const today = parseLocalDate(todayIso);
  return Math.max(1, Math.ceil((today.getTime() - checkOut.getTime()) / DAY_MS));
};

// UnifiedBookingModal's onBookingCreated forwards the raw booking/guest objects it built
// (see UnifiedBookingModal.tsx `onBookingCreated?: (booking: Booking & { room_number?: string }, guest: Guest) => void`),
// whose booking object carries an optional `room_number` overlay on the declared `Booking`
// shape. Keep this local alias in sync with that hand-off type.
// `first_name`/`last_name` are NOT part of the real `Guest` API type (only `full_name` is) —
// kept optional here since the fallback that reads them is effectively dead code today.
type BookingCreatedPayload = Booking & { room_number?: string };

const VALID_ROOM_STATUS_FILTERS: ReadonlyArray<RoomStatusType | 'all'> = [
  'all',
  'available',
  'occupied',
  'reserved',
  'dirty',
  'maintenance',
];

const RoomManagementPage: React.FC = () => {
  const { t } = useTranslation('rooms');
  const navigate = useNavigate();
  const [searchParams] = useSearchParams();
  const theme = useTheme();
  const { format: formatCurrency, symbol: currencySymbol } = useCurrency();
  const { hasPermission } = useAuth();
  const canReadBookings = hasPermission('bookings:read');
  const canReadGuests = hasPermission('guests:read');
  // Unified booking modal state — declared before useRoomData because it gates
  // the guest-list query (guests are only needed once the modal opens).
  const [unifiedBookingOpen, setUnifiedBookingOpen] = useState(false);
  const [unifiedBookingType, setUnifiedBookingType] = useState<BookingType | undefined>(undefined);
  const {
    rooms,
    guests,
    loading,
    error: dataError,
    roomBookings,
    reservedBookings,
    allBookingsData,
    reload: loadData,
    reloadRooms: loadRooms,
    reloadBookings: loadBookings,
  } = useRoomData(unifiedBookingOpen && canReadGuests, canReadBookings);
  const showSnackbar = useCallback((message: string, severity: ApiNotificationSeverity) => {
    emitApiNotification({ message, severity });
  }, []);

  // Shared checkout flow (no read-only receipt view on this page).
  const checkoutFlow = useCheckoutFlow({
    onAfterCheckout: () => loadData(),
    successMessage: (b, late) =>
      late
        ? t('notifications.checkoutLatePenalty', { room: b.room_number, penalty: late.penalty })
        : t('notifications.checkoutSuccess', { room: b.room_number }),
    notify: (message, severity) => showSnackbar(message, (severity ?? 'success') as ApiNotificationSeverity),
  });
  // Stable useCallback inside the hook — destructured so it can be a dep of
  // memoized handlers below (the checkoutFlow object itself is a fresh
  // literal every render).
  const { openCheckout } = checkoutFlow;
  const {
    notesDialogOpen,
    notesRoom,
    editingNotes,
    setEditingNotes,
    savingNotes,
    openRoomNotes,
    closeRoomNotes,
    saveRoomNotes,
  } = useRoomNotes({ reload: loadData, showSnackbar });
  const {
    bookingNotesDialogOpen,
    bookingNotesEditBooking,
    editedBookingNotes,
    setEditedBookingNotes,
    editedCleaningPreference,
    setEditedCleaningPreference,
    savingBookingNotes,
    openBookingNotes: handleEditBookingNotes,
    closeBookingNotes,
    saveBookingNotes: handleSaveBookingNotes,
  } = useBookingNotes({ reload: loadData, showSnackbar });
  const {
    roomStatusFilter,
    setRoomStatusFilter,
    attrFilters,
    toggleAttrFilter,
    floorFilter,
    setFloorFilter,
    wings = [],
    wingFilter = 'all',
    setWingFilter,
    roomSearch,
    setRoomSearch,
    sorting = DEFAULT_ROOM_SORT,
    setSorting,
    resetSorting,
    isDefaultSort = true,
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
  } = useRoomManagementFilters({ rooms, roomBookings, reservedBookings });

  const routedStatus = searchParams.get('status') || '';
  const routedSearch = searchParams.get('search') || '';
  const [prevRoutedStatus, setPrevRoutedStatus] = useState('');
  if (routedStatus !== prevRoutedStatus) {
    setPrevRoutedStatus(routedStatus);
    if ((VALID_ROOM_STATUS_FILTERS as readonly string[]).includes(routedStatus)) {
      setRoomStatusFilter(routedStatus as RoomStatusType | 'all');
    }
  }
  const [prevRoutedSearch, setPrevRoutedSearch] = useState('');
  if (routedSearch !== prevRoutedSearch) {
    setPrevRoutedSearch(routedSearch);
    if (routedSearch) {
      setRoomSearch(routedSearch);
    }
  }
  const [menuPosition, setMenuPosition] = useState<{ top: number; left: number } | null>(null);
  const [selectedRoom, setSelectedRoom] = useState<Room | null>(null);
  const [selectedBooking, setSelectedBooking] = useState<BookingWithDetails | null>(null);
  const handleMenuClose = useCallback(() => {
    setMenuPosition(null);
  }, []);
  const reservedCheckIn = useReservedCheckInWorkflow({
    reload: loadData,
    showSnackbar,
  });
  // Stable reference for use in memoized callback deps below (the reservedCheckIn
  // object itself is a fresh literal every render; openWithBooking is the useCallback
  // inside the hook and is what actually needs to be tracked).
  const { openWithBooking: openReservedCheckIn } = reservedCheckIn;
  const guestCreditsWorkflow = useGuestCreditsWorkflow({
    guests,
    rooms,
    allBookings: allBookingsData,
    reloadRooms: loadRooms,
    reloadBookings: loadBookings,
    showSnackbar,
    onCloseMenu: handleMenuClose,
  });
  const upcomingBookings = useUpcomingBookingsDialog({
    allBookings: allBookingsData,
    onSelectRoom: setSelectedRoom,
    onCloseMenu: handleMenuClose,
  });

  // Dialogs
  const [historyDialogOpen, setHistoryDialogOpen] = useState(false);
  const [roomDetailsDialogOpen, setRoomDetailsDialogOpen] = useState(false);
  const [changeRoomDialogOpen, setChangeRoomDialogOpen] = useState(false);
  const [updateCheckoutDialogOpen, setUpdateCheckoutDialogOpen] = useState(false);
  const [updateCheckoutBooking, setUpdateCheckoutBooking] = useState<BookingWithDetails | null>(null);
  const [overdueCheckoutDialogOpen, setOverdueCheckoutDialogOpen] = useState(false);
  const [complimentaryDialogOpen, setComplimentaryDialogOpen] = useState(false);
  const [roomBlockModalOpen, setRoomBlockModalOpen] = useState(false);
  const [roomBlockInitialRoomId, setRoomBlockInitialRoomId] = useState<number | null>(null);

  const [viewMode, setViewMode] = useState<'grid' | 'rack'>('grid');
  const [selectionMode, setSelectionMode] = useState(false);
  const [selectedRoomIds, setSelectedRoomIds] = useState<Set<string>>(new Set());
  const [bulkStatus, setBulkStatus] = useState<string>('available');
  const [bulkNotes, setBulkNotes] = useState('');
  const [bulkSubmitting, setBulkSubmitting] = useState(false);
  const [bulkResult, setBulkResult] = useState<BulkRoomStatusResult | null>(null);

  const canUpdateRooms = hasPermission('rooms:update');
  const canManageAmenities = hasPermission('rooms:manage');

  const handleToggleRoomSelection = useCallback((roomId: string) => {
    setSelectedRoomIds((prev) => {
      const next = new Set(prev);
      if (next.has(roomId)) {
        next.delete(roomId);
      } else {
        next.add(roomId);
      }
      return next;
    });
  }, []);

  const handleSelectAllVisible = useCallback(() => {
    setSelectedRoomIds(new Set(filteredRooms.map((r) => String(r.id))));
  }, [filteredRooms]);

  const handleClearSelection = useCallback(() => {
    setSelectedRoomIds(new Set());
  }, []);

  const handleToggleSelectionMode = useCallback(() => {
    setSelectionMode((prev) => {
      if (prev) {
        setSelectedRoomIds(new Set());
        setBulkResult(null);
      }
      return !prev;
    });
  }, []);

  const handleApplyBulkStatus = useCallback(async () => {
    const ids = Array.from(selectedRoomIds)
      .map((id) => Number(id))
      .filter((id) => Number.isFinite(id));
    if (ids.length === 0) return;

    setBulkSubmitting(true);
    setBulkResult(null);
    try {
      const result = await RoomsService.bulkRoomStatus({
        room_ids: ids,
        status: bulkStatus,
        notes: bulkNotes.trim() || undefined,
      });
      setBulkResult(result);
      showSnackbar(
        t('bulk.toastSummary', {
          succeeded: result.succeeded.length,
          failed: result.failed.length,
        }),
        result.failed.length > 0 ? 'warning' : 'success',
      );
      if (result.succeeded.length > 0) {
        await loadData();
      }
    } catch (err) {
      showSnackbar(errorMessage(err, t('bulk.failed')), 'error');
    } finally {
      setBulkSubmitting(false);
    }
  }, [bulkNotes, bulkStatus, loadData, selectedRoomIds, showSnackbar, t]);

  const rackRows = useMemo(() => {
    const floorMap = new Map<string, { floorValue: number | null; rooms: Room[] }>();
    for (const room of filteredRooms) {
      const ext = room as RoomExtended;
      const floorVal = ext.floor ?? null;
      const key = floorVal == null ? 'unassigned' : `f-${floorVal}`;
      const existing = floorMap.get(key);
      if (existing) {
        existing.rooms.push(room);
      } else {
        floorMap.set(key, { floorValue: floorVal, rooms: [room] });
      }
    }

    const floorDesc = sorting[0]?.id === 'floor' && sorting[0]?.desc;
    const wingDesc = sorting[0]?.id === 'wing' && sorting[0]?.desc;

    return Array.from(floorMap.values())
      .sort((a, b) => {
        if (a.floorValue == null && b.floorValue == null) return 0;
        if (a.floorValue == null) return 1;
        if (b.floorValue == null) return -1;
        return floorDesc ? b.floorValue - a.floorValue : a.floorValue - b.floorValue;
      })
      .map((group) => {
        const wingMap = new Map<string, Room[]>();
        for (const room of group.rooms) {
          const wingName = (room as RoomExtended).wing?.trim() || '';
          const list = wingMap.get(wingName);
          if (list) {
            list.push(room);
          } else {
            wingMap.set(wingName, [room]);
          }
        }
        const wingColumns = Array.from(wingMap.entries())
          .sort(([wa], [wb]) => {
            if (!wa && !wb) return 0;
            if (!wa) return 1;
            if (!wb) return -1;
            return wingDesc ? wb.localeCompare(wa) : wa.localeCompare(wb);
          })
          .map(([wingName, wingRooms]) => ({
            wingName,
            // filteredRooms is already ordered by the active multi-sort stack
            rooms: wingRooms,
          }));

        return {
          floorValue: group.floorValue,
          wingColumns,
        };
      });
  }, [filteredRooms, sorting]);

  const roomNumberById = useMemo(() => {
    const map = new Map<number, string>();
    for (const r of rooms) {
      map.set(Number(r.id), r.room_number);
    }
    return map;
  }, [rooms]);

  // Notes and status editing state
  const [roomStatusDialogOpen, setRoomStatusDialogOpen] = useState(false);
  const [complimentaryReason, setComplimentaryReason] = useState('');
  const [markingComplimentary, setMarkingComplimentary] = useState(false);

  // Room change state
  const [newSelectedRoom, setNewSelectedRoom] = useState<Room | null>(null);
  const [changingRoom, setChangingRoom] = useState(false);
  const [changeRoomCustomRate, setChangeRoomCustomRate] = useState<string>('');

  // Room history state
  const [roomHistory, setRoomHistory] = useState<RoomHistory[]>([]);
  const [loadingHistory, setLoadingHistory] = useState(false);

  // Get configurable payment methods from hotel settings
  // Can be modified in Settings page or by editing hotelSettings.ts
  const PAYMENT_METHODS = useMemo(() => getHotelSettings().payment_methods, []);
  const todayIso = formatLocalDate();

  const roomById = useMemo(() => {
    return new Map(rooms.map((room) => [String(room.id), room]));
  }, [rooms]);

  const overdueCheckoutBookings = useMemo(() => {
    return allBookingsData
      .filter((booking) => {
        const status = String(booking.status || '');
        return (
          (status === 'checked_in' || status === 'auto_checked_in') &&
          Boolean(booking.check_out_date) &&
          getDateOnly(booking.check_out_date) < todayIso
        );
      })
      .sort((a, b) => {
        const dateSort = getDateOnly(a.check_out_date).localeCompare(getDateOnly(b.check_out_date));
        if (dateSort !== 0) return dateSort;
        return String(a.room_number || '').localeCompare(String(b.room_number || ''), undefined, { numeric: true });
      });
  }, [allBookingsData, todayIso]);

  // room_id -> days past checkout, for the per-card OVERDUE badge.
  const overdueDaysByRoom = useMemo(() => {
    const map = new Map<string, number>();
    overdueCheckoutBookings.forEach((booking) => {
      map.set(String(booking.room_id), getOverdueDays(booking.check_out_date, todayIso));
    });
    return map;
  }, [overdueCheckoutBookings, todayIso]);

  // Rooms and bookings poll themselves via refetchInterval in useRoomData,
  // which also pauses while the tab is hidden.

  // Refetch errors surface as a snackbar when rooms are on screen; an
  // initial-load failure shows the persistent inline alert instead.
  useEffect(() => {
    if (dataError && rooms.length > 0) showSnackbar(dataError, 'error');
  }, [dataError, rooms.length, showSnackbar]);

  // Memoized callbacks for UnifiedBookingModal to prevent re-renders during periodic refresh
  const handleUnifiedBookingClose = useCallback(() => {
    setUnifiedBookingOpen(false);
    setUnifiedBookingType(undefined);
  }, []);

  const handleUnifiedBookingSuccess = useCallback((message: string) => {
    showSnackbar(message, 'success');
  }, [showSnackbar]);

  const handleUnifiedBookingError = useCallback((message: string) => {
    showSnackbar(message, 'error');
  }, [showSnackbar]);

  const handleUnifiedBookingCreated = useCallback((booking: BookingCreatedPayload, guest: Guest) => {
    // Convert to BookingWithDetails for the reserved check-in dialog. `booking`/`guest`
    // are the raw objects UnifiedBookingModal passes through onBookingCreated — they can
    // carry fields beyond the declared Booking/Guest shapes (see
    // UnifiedBookingModal.tsx:503, which bolts `room_number` onto the booking object).
    // `as BookingWithDetails` mirrors that: BookingWithDetails requires fields (e.g.
    // `price_per_night`) that Booking/booking here does not carry, so this was already
    // an incomplete object before typing (previously masked by `any`) — flagged in the
    // task report rather than invented here.
    const bwd = {
      ...booking,
      guest_name: guest.nick_name || `${guest.first_name || ''} ${guest.last_name || ''}`.trim(),
      guest_email: guest.email || '',
      guest_phone: guest.phone || '',
      room_number: booking.room_number || String(booking.room_id),
      room_type: booking.room_type || '',
      booking_number: booking.folio_number || booking.booking_number || '',
    } as BookingWithDetails;
    openReservedCheckIn(bwd, booking.payment_method || 'Cash');
  }, [openReservedCheckIn]);

  // useCallback'd handlers keep memoized RoomCards from re-rendering on every
  // parent state change (menu open/close, dialog toggles, poll refetches).
  const handleMenuOpen = useCallback((anchor: RoomMenuAnchor, room: Room) => {
    if ('preventDefault' in anchor) {
      anchor.preventDefault();
      setMenuPosition({ top: anchor.clientY, left: anchor.clientX });
    } else {
      setMenuPosition(anchor);
    }
    setSelectedRoom(room);
  }, []);

  // Room Actions - Unified Booking Modal
  const openUnifiedBooking = useCallback((room: Room, bookingType?: BookingType) => {
    setSelectedRoom(room);
    setUnifiedBookingType(bookingType);
    setUnifiedBookingOpen(true);
  }, []);

  const handleCheckIn = useCallback((room: Room) => {
    const reservedBooking = reservedBookings.get(room.id);
    if (reservedBooking && isAwaitingPaymentBookingStatus(reservedBooking.status)) {
      // The room is held for an unpaid / awaiting-confirmation booking. The
      // backend check-in accepts only confirmed/pending, so say why instead of
      // opening a dialog that would fail — and never fall through to a new
      // booking on a held room.
      showSnackbar(t('notifications.awaitingPaymentNoCheckIn'), 'warning');
      return;
    }
    if (reservedBooking) {
      // Reserved rooms go through the streamlined check-in dialog.
      setSelectedRoom(room);
      openReservedCheckIn(reservedBooking);
      return;
    }

    // No reservation on file — fall back to the unified booking flow.
    openUnifiedBooking(room, 'online');
  }, [reservedBookings, openReservedCheckIn, openUnifiedBooking, showSnackbar, t]);

  const handleCheckOut = useCallback((room: Room) => {
    setSelectedRoom(room);
    // Find the active booking for this room
    const booking = roomBookings.get(room.id);
    if (booking) {
      setSelectedBooking(booking);
      openCheckout(booking);
    } else {
      showSnackbar(t('notifications.noActiveBooking'), 'warning');
    }
  }, [roomBookings, openCheckout, showSnackbar, t]);

  const handleUpdateStatus = (room: Room) => {
    setSelectedRoom(room);
    setRoomStatusDialogOpen(true);
  };

  const handleSaveRoomStatus = async (roomId: string | number, input: RoomStatusUpdateInput) => {
    // Send the requested status as-is. The backend decides whether to flip an
    // "available" request to "reserved" — but only for a reservation arriving
    // today after the configured check-in time. Pre-empting that here (forcing
    // "reserved" for any upcoming booking, with no booking_id) made the backend
    // reject the request, so rooms with a future booking could never be set
    // available.
    const updated = await RoomsService.updateRoomStatus(roomId, input);

    showSnackbar(t('notifications.statusUpdated', { status: getLocalizedStatusLabel(t, updated?.status ?? input.status) }), 'success');
    loadData();
  };

  const handleMakeDirty = async (room: Room) => {
    try {
      // Update room status to dirty (needs cleaning)
      await RoomsService.updateRoomStatus(room.id, {
        status: 'dirty',
        notes: 'Room marked as dirty - requires cleaning',
      });

      showSnackbar(t('notifications.markedDirty', { room: room.room_number }), 'success');
      await loadData(); // Reload all data including rooms and bookings
    } catch (error) {
      showSnackbar(error instanceof Error && error.message ? error.message : t('errors.updateStatus'), 'error');
    }
  };

  const handleMarkAvailable = useCallback(async (room: Room) => {
    try {
      // Request "available"; the backend keeps reserved-dirty rooms reserved
      // when an active reservation still exists.
      const updated = await RoomsService.updateRoomStatus(room.id, {
        status: 'available',
        notes: 'Room marked as available',
      });

      showSnackbar(t('notifications.roomStatusChanged', { room: room.room_number, status: getLocalizedStatusLabel(t, updated?.status ?? 'available') }), 'success');
      await loadData(); // Reload all data including rooms and bookings
    } catch (error) {
      showSnackbar(error instanceof Error && error.message ? error.message : t('errors.updateStatus'), 'error');
    }
  }, [loadData, showSnackbar, t]);

  const handleMaintenance = async (room: Room) => {
    try {
      await RoomsService.updateRoomStatus(room.id, {
        status: 'maintenance',
        notes: 'Room under maintenance',
      });
      showSnackbar(t('notifications.setMaintenance', { room: room.room_number }), 'success');
      await loadData(); // Reload all data including rooms and bookings
    } catch (error) {
      showSnackbar(error instanceof Error && error.message ? error.message : t('errors.updateStatus'), 'error');
    }
  };

  const handleViewUpcomingBookings = upcomingBookings.openForRoom;

  const handleShowHistory = async (room: Room) => {
    setSelectedRoom(room);
    setHistoryDialogOpen(true);

    // Load room history
    try {
      setLoadingHistory(true);
      const history = await RoomsService.getRoomHistory(room.id);
      setRoomHistory(history);
    } catch (error) {
      showSnackbar(error instanceof Error && error.message ? error.message : t('errors.loadHistory'), 'error');
      setRoomHistory([]);
    } finally {
      setLoadingHistory(false);
    }
  };

  const handleViewGuestDetails = guestCreditsWorkflow.openGuestDetails;

  const handleRoomProperties = (room: Room) => {
    setSelectedRoom(room);
    setRoomDetailsDialogOpen(true);
  };

  const handleEditNotes = useCallback((room: Room) => {
    setSelectedRoom(room);
    openRoomNotes(room);
  }, [openRoomNotes]);

  const handleChangeRoom = useCallback((room: Room) => {
    setSelectedRoom(room);
    setNewSelectedRoom(null);
    setChangeRoomCustomRate('');
    // Get the active booking for this room
    const booking = roomBookings.get(room.id);
    setSelectedBooking(booking || null);
    setChangeRoomDialogOpen(true);
  }, [roomBookings]);

  const handleUpdateCheckoutDate = (room: Room) => {
    const booking = roomBookings.get(room.id);
    if (booking) {
      setUpdateCheckoutBooking(booking);
      setUpdateCheckoutDialogOpen(true);
    }
  };

  const handleReviewCheckout = (booking: BookingWithDetails) => {
    const room = roomById.get(String(booking.room_id)) ?? null;
    setSelectedRoom(room);
    setSelectedBooking(booking);
    setOverdueCheckoutDialogOpen(false);
    checkoutFlow.openCheckout(booking);
  };

  const handleReviewUpdateCheckout = (booking: BookingWithDetails) => {
    const room = roomById.get(String(booking.room_id)) ?? null;
    setSelectedRoom(room);
    setUpdateCheckoutBooking(booking);
    setOverdueCheckoutDialogOpen(false);
    setUpdateCheckoutDialogOpen(true);
  };

  const handleConfirmRoomChange = async () => {
    if (!selectedRoom || !newSelectedRoom || !selectedBooking) {
      showSnackbar(t('notifications.selectNewRoom'), 'warning');
      return;
    }

    try {
      setChangingRoom(true);

      // Determine the effective rate
      const customRate = toMoneyNumber(changeRoomCustomRate);
      const effectiveRate = changeRoomCustomRate.trim() && isGreaterMoney(customRate, 0)
        ? customRate
        : toMoneyNumber(newSelectedRoom.price_per_night);
      const priceDifference = subtractMoney(effectiveRate, selectedRoom.price_per_night);

      // One transactional call: booking reassignment + rate override + old
      // room→dirty + new room→occupied + room_changes/history audit rows.
      // (Previously three separate API calls that could half-apply.)
      await RoomsService.executeRoomChange(selectedRoom.id, String(newSelectedRoom.id), {
        roomRateOverride: effectiveRate,
        reason: `Guest moved from room ${selectedRoom.room_number} to ${newSelectedRoom.room_number}`,
      });

      const changeMessage = isGreaterMoney(priceDifference, 0)
        ? t('notifications.changeRoomCharge', { symbol: currencySymbol, amount: Math.abs(priceDifference).toFixed(2) })
        : isLessMoney(priceDifference, 0)
        ? t('notifications.changeRoomCredit', { symbol: currencySymbol, amount: Math.abs(priceDifference).toFixed(2) })
        : t('notifications.changeRoomNoCharge');

      showSnackbar(changeMessage, 'success');
      setChangeRoomDialogOpen(false);
      setNewSelectedRoom(null);
      await loadData();
    } catch (error) {
      showSnackbar(error instanceof Error && error.message ? error.message : t('errors.changeRoom'), 'error');
    } finally {
      setChangingRoom(false);
    }
  };

  const handleMarkComplimentary = (room: Room) => {
    setSelectedRoom(room);
    // Get the reserved booking for this room
    const booking = reservedBookings.get(room.id);
    if (booking) {
      setSelectedBooking(booking);
      setComplimentaryReason('');
      setComplimentaryDialogOpen(true);
    } else {
      showSnackbar(t('notifications.noPendingBooking'), 'warning');
    }
  };

  const handleConfirmMarkComplimentary = async () => {
    if (!selectedBooking) {
      showSnackbar(t('notifications.noBookingSelected'), 'warning');
      return;
    }

    try {
      setMarkingComplimentary(true);

      // Call API to mark booking as complimentary
      const result = await BookingsService.markBookingComplimentary(selectedBooking.id, complimentaryReason || undefined);

      showSnackbar(t('notifications.markedComplimentary', { count: result.nights_credited, roomType: result.room_type }), 'success');
      setComplimentaryDialogOpen(false);
      setComplimentaryReason('');
      setSelectedBooking(null);
      await loadData();
    } catch (error) {
      showSnackbar(error instanceof Error && error.message ? error.message : t('errors.markComplimentary'), 'error');
    } finally {
      setMarkingComplimentary(false);
    }
  };

  const getMenuLayout = (room: Room | null): MenuLayout => {
    if (!room) return { sections: [] };

    const { computedStatus, booking, reservedBooking, isOccupied, isReserved, isAwaitingPayment, isComplimentary } = getRoomStatusInfo(room);
    const isMaintenance = computedStatus === 'maintenance';
    const isReservedDirty = computedStatus === 'reserved_dirty';
    const layout: MenuLayout = { sections: [] };

    // Primary action — anchors the menu with the most likely next step for this room state
    if (isOccupied) {
      layout.primary = { label: t('menu.checkOut'), icon: <LogoutIcon />, onClick: handleCheckOut, color: 'error' };
    } else if (isReserved && reservedBooking && !isAwaitingPayment) {
      layout.primary = { label: t('menu.checkInGuest'), icon: <LoginIcon />, onClick: handleCheckIn, color: 'primary', dark: true };
    } else if (isReserved && reservedBooking) {
      // Held for an awaiting-payment booking: no check-in and no new booking
      // on this room; the booking section below still lists it.
    } else if (isReservedDirty) {
      layout.primary = { label: t('menu.markClean'), icon: <SparkleIcon />, onClick: handleMarkAvailable, color: 'success', dark: true };
    } else if (!isMaintenance) {
      layout.primary = { label: t('menu.newBooking'), icon: <PersonAddIcon />, onClick: openUnifiedBooking, dark: true };
    }

    // BOOKING section
    const bookingActions: RoomAction[] = [];
    if (!isMaintenance) {
      bookingActions.push({
        id: 'upcoming',
        label: t('menu.upcomingBookings'),
        icon: <CalendarIcon />,
        onClick: handleViewUpcomingBookings,
      });
    }
    if (isOccupied && booking) {
      bookingActions.push({ id: 'change-room', label: t('menu.changeRoom'), icon: <SwapIcon />, onClick: handleChangeRoom });
      bookingActions.push({ id: 'update-checkout', label: t('menu.extendCheckout'), icon: <ExtendIcon />, onClick: handleUpdateCheckoutDate });
    }
    if (isOccupied && booking?.guest_id) {
      bookingActions.push({ id: 'guest-details', label: t('menu.guestDetails'), icon: <PersonIcon />, onClick: () => handleViewGuestDetails(booking.guest_id) });
    }
    // Booking notes (remarks + cleaning preference) — the card's inline editor
    // is hidden on phone, so the menu carries the action for every size. Same
    // gate the card used: an attached active or arriving booking.
    const notesBooking = booking ?? reservedBooking;
    if (notesBooking) {
      bookingActions.push({
        id: 'booking-notes',
        label: t('actions.editBookingNotes'),
        icon: <NotesIcon />,
        onClick: () => handleEditBookingNotes(notesBooking),
      });
    }
    if (isComplimentary) {
      bookingActions.push({
        id: 'complimentary-info',
        label: t('menu.freeGiftBooking'),
        icon: <GiftIcon />,
        color: 'var(--hotel-chart-4)',
        secondary: t('menu.freeGiftNoCancel'),
        onClick: () => {
          showSnackbar(t('menu.freeGiftNotice'), 'warning');
        },
      });
    }
    // Marking complimentary is limited to confirmed/pending bookings server-side.
    if (isReserved && reservedBooking && !reservedBooking.is_complimentary && !isAwaitingPayment) {
      bookingActions.push({ id: 'mark-complimentary', label: t('menu.markComplimentary'), icon: <GiftIcon />, color: 'var(--hotel-chart-4)', onClick: handleMarkComplimentary });
    }
    if (bookingActions.length > 0) {
      layout.sections.push({ title: t('menu.sectionBooking'), actions: bookingActions });
    }

    // HOUSEKEEPING section
    const hkActions: RoomAction[] = [];
    hkActions.push({ id: 'update-status', label: t('menu.updateStatus'), icon: <BuildIcon />, onClick: handleUpdateStatus });
    layout.sections.push({ title: t('menu.sectionHousekeeping'), actions: hkActions });

    // ROOM section
    layout.sections.push({
      title: t('menu.sectionRoom'),
      actions: [
        { id: 'history', label: t('menu.roomHistory'), icon: <HistoryIcon />, onClick: handleShowHistory },
        { id: 'edit-notes', label: t('menu.editNotes'), icon: <NotesIcon />, onClick: handleEditNotes },
        { id: 'properties', label: t('menu.properties'), icon: <SettingsIcon />, onClick: handleRoomProperties },
      ],
    });

    return layout;
  };

  if (loading) {
    return (
      <Box sx={{ px: { xs: 0, md: 2.5 }, py: { xs: 1, md: 2.5 } }}>
        <Skeleton variant="rounded" height={130} sx={{ borderRadius: 2 }} />
        <Box
          sx={{
            display: 'grid',
            gridTemplateColumns: {
              xs: 'repeat(2, minmax(0, 1fr))',
              sm: 'repeat(3, minmax(0, 1fr))',
              md: 'repeat(5, minmax(0, 1fr))',
              lg: 'repeat(7, minmax(0, 1fr))',
            },
            gap: 1.5,
            mt: 1.5,
          }}
        >
          {Array.from({ length: 14 }, (_, i) => (
            <Skeleton key={i} variant="rounded" height={250} sx={{ borderRadius: 2.5 }} />
          ))}
        </Box>
      </Box>
    );
  }

  return (
    <Box sx={{ px: { xs: 0, md: 2.5 }, py: { xs: 1, md: 2.5 } }}>
      {/* Header */}
      <RoomManagementHeader
        rooms={filteredRooms}
        occupancyRate={occupancyRate}
        availableCount={availableCount}
        occupiedCount={occupiedCount}
        reservedCount={reservedCount}
        dirtyCount={dirtyCount}
        maintenanceCount={maintenanceCount}
        statusFilter={roomStatusFilter}
        onStatusFilterChange={setRoomStatusFilter}
        filterOptions={filterOptions}
        attrFilters={attrFilters}
        onToggleAttr={toggleAttrFilter}
        smokingCount={smokingCount}
        dailyCleaningCount={dailyCleaningCount}
        noCleaningCount={noCleaningCount}
        floors={floors}
        floorFilter={floorFilter}
        onFloorFilterChange={setFloorFilter}
        wings={wings}
        wingFilter={wingFilter}
        onWingFilterChange={setWingFilter}
        viewMode={viewMode}
        onViewModeChange={setViewMode}
        selectionMode={selectionMode}
        onToggleSelectionMode={canUpdateRooms ? handleToggleSelectionMode : undefined}
        roomSearch={roomSearch}
        onRoomSearchChange={setRoomSearch}
        sorting={sorting}
        onSortingChange={setSorting}
        isDefaultSort={isDefaultSort}
        onResetSort={resetSorting}
        prioritySort={prioritySort}
        onTogglePrioritySort={togglePrioritySort}
      />
      {dataError && rooms.length === 0 && (
        <Alert
          severity="error"
          action={
            <Button
              color="inherit"
              size="small"
              onClick={() => loadData()}
              sx={{ fontWeight: 800 }}
            >
              {t('common:state.retry')}
            </Button>
          }
          sx={{ mt: 1.5, border: '1px solid', borderColor: 'error.light', alignItems: 'center' }}
        >
          {dataError}
        </Alert>
      )}
      {overdueCheckoutBookings.length > 0 && (
        <Alert
          severity="warning"
          action={
            <Button
              color="inherit"
              size="small"
              onClick={() => setOverdueCheckoutDialogOpen(true)}
              sx={{ fontWeight: 800 }}
            >
              {t('overdue.review')}
            </Button>
          }
          sx={{
            mt: 1.5,
            border: '1px solid',
            borderColor: 'warning.light',
            alignItems: 'center',
          }}
        >
          <Typography variant="body2" sx={{ fontWeight: 800 }}>
            {t('overdue.bannerTitle', { count: overdueCheckoutBookings.length })}
          </Typography>
          <Typography variant="caption" sx={{
            color: "text.secondary"
          }}>
            {t('overdue.bannerBody')}
          </Typography>
        </Alert>
      )}
      {/* Room Grid */}
      <Paper
        elevation={0}
        sx={{
          bgcolor: 'background.default',
          border: '1px solid',
          borderTop: 0,
          borderColor: 'divider',
          borderRadius: '0 0 12px 12px',
          p: { xs: 1.25, md: 2 },
        }}
      >
      {selectionMode && canUpdateRooms && (
        <Paper
          variant="outlined"
          sx={{
            mb: 2,
            p: 1.5,
            bgcolor: 'background.paper',
            display: 'flex',
            flexWrap: 'wrap',
            alignItems: 'center',
            gap: 1.5,
          }}
        >
          <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
            {t('bulk.selectedCount', { count: selectedRoomIds.size })}
          </Typography>
          <Button size="small" variant="text" onClick={handleSelectAllVisible}>
            {t('bulk.selectAllVisible')}
          </Button>
          <Button size="small" variant="text" onClick={handleClearSelection} disabled={selectedRoomIds.size === 0}>
            {t('bulk.clearSelection')}
          </Button>
          <FormControl size="small" sx={{ minWidth: 170 }}>
            <InputLabel>{t('bulk.targetStatus')}</InputLabel>
            <Select
              value={bulkStatus}
              label={t('bulk.targetStatus')}
              onChange={(e) => setBulkStatus(e.target.value)}
            >
              <MenuItem value="available">{getLocalizedStatusLabel(t, 'available')}</MenuItem>
              <MenuItem value="dirty">{getLocalizedStatusLabel(t, 'dirty')}</MenuItem>
              <MenuItem value="cleaning">{getLocalizedStatusLabel(t, 'cleaning')}</MenuItem>
              <MenuItem value="maintenance">{getLocalizedStatusLabel(t, 'maintenance')}</MenuItem>
              <MenuItem value="out_of_order">{getLocalizedStatusLabel(t, 'out_of_order')}</MenuItem>
            </Select>
          </FormControl>
          <TextField
            size="small"
            value={bulkNotes}
            onChange={(e) => setBulkNotes(e.target.value)}
            placeholder={t('bulk.notesPlaceholder')}
            sx={{ minWidth: 200, flex: { sm: '1 1 200px' } }}
          />
          <Button
            size="small"
            variant="contained"
            disabled={selectedRoomIds.size === 0 || bulkSubmitting}
            onClick={handleApplyBulkStatus}
          >
            {bulkSubmitting ? t('bulk.applying') : t('bulk.applyAction', { count: selectedRoomIds.size })}
          </Button>
        </Paper>
      )}
      {bulkResult && (
        <Alert
          severity={bulkResult.failed.length > 0 ? 'warning' : 'success'}
          onClose={() => setBulkResult(null)}
          sx={{ mb: 2 }}
        >
          <Typography variant="body2" sx={{ fontWeight: 700 }}>
            {t('bulk.resultSummary', {
              succeeded: bulkResult.succeeded.length,
              failed: bulkResult.failed.length,
            })}
          </Typography>
          {bulkResult.failed.length > 0 && (
            <Stack spacing={0.25} sx={{ mt: 0.5 }}>
              {bulkResult.failed.map((f) => (
                <Typography key={f.room_id} variant="caption">
                  {t('bulk.failedItem', {
                    room: roomNumberById.get(f.room_id) ?? String(f.room_id),
                    error: f.error,
                  })}
                </Typography>
              ))}
            </Stack>
          )}
        </Alert>
      )}
      {viewMode === 'rack' ? (
        <Stack spacing={2}>
          {rackRows.map((row) => (
            <Paper key={row.floorValue ?? 'unassigned'} variant="outlined" sx={{ p: 1.5, bgcolor: 'background.paper' }}>
              <Typography variant="subtitle2" sx={{ fontWeight: 800, mb: 1.25 }}>
                {row.floorValue == null
                  ? t('rack.unassignedFloor')
                  : t('header.floorN', { floor: row.floorValue })}
              </Typography>
              <Box
                sx={{
                  display: 'grid',
                  gridTemplateColumns: {
                    xs: '1fr',
                    md: `repeat(${Math.min(Math.max(row.wingColumns.length, 1), 3)}, minmax(0, 1fr))`,
                  },
                  gap: 1.5,
                }}
              >
                {row.wingColumns.map((col) => (
                  <Box
                    key={`${row.floorValue ?? 'unassigned'}-${col.wingName || 'unassigned-wing'}`}
                    sx={{
                      p: 1.25,
                      borderRadius: 1.5,
                      border: '1px solid',
                      borderColor: 'divider',
                      bgcolor: 'background.default',
                    }}
                  >
                    <Typography variant="caption" color="text.secondary" sx={{ fontWeight: 700, display: 'block', mb: 1 }}>
                      {col.wingName
                        ? t('header.wingN', { wing: col.wingName })
                        : t('rack.unassignedWing')}
                      {' · '}
                      {t('header.roomsCount', { count: col.rooms.length })}
                    </Typography>
                    <Box
                      sx={{
                        display: 'grid',
                        gridTemplateColumns: 'repeat(auto-fill, minmax(150px, 1fr))',
                        gap: 1,
                      }}
                    >
                      {col.rooms.map((room) => {
                        const info = getRoomStatusInfo(room);
                        const cardFill = getRoomCardFill(info.computedStatus);
                        const isSelected = selectedRoomIds.has(String(room.id));
                        const cardEl = (
                          <RoomCard
                            key={room.id}
                            room={room}
                            computedStatus={info.computedStatus}
                            statusLabel={getLocalizedStatusShortLabel(t, info.computedStatus)}
                            booking={info.booking}
                            reservedBooking={info.reservedBooking}
                            hasReservationForToday={info.hasReservationForToday}
                            isOccupied={info.isOccupied}
                            isReservedToday={info.isReservedToday}
                            isAwaitingPayment={info.isAwaitingPayment}
                            isComplimentary={info.isComplimentary}
                            overdueDays={overdueDaysByRoom.get(room.id)}
                            cardFill={cardFill}
                            onMenuOpen={handleMenuOpen}
                            onEditNotes={handleEditNotes}
                            onEditBookingNotes={handleEditBookingNotes}
                            onCheckOut={handleCheckOut}
                            onChangeRoom={handleChangeRoom}
                            onCheckIn={handleCheckIn}
                            onNewBooking={openUnifiedBooking}
                            onMarkAvailable={handleMarkAvailable}
                          />
                        );
                        if (!selectionMode) return cardEl;
                        return (
                          <Box key={room.id} sx={{ position: 'relative' }}>
                            <Checkbox
                              size="small"
                              checked={isSelected}
                              onChange={() => handleToggleRoomSelection(String(room.id))}
                              onClick={(e) => e.stopPropagation()}
                              slotProps={{ input: { 'aria-label': t('bulk.selectRoomAria', { room: room.room_number }) } }}
                              sx={{
                                position: 'absolute',
                                top: 4,
                                right: 4,
                                zIndex: 2,
                                bgcolor: 'background.paper',
                                borderRadius: 1,
                                p: 0.25,
                              }}
                            />
                            {cardEl}
                          </Box>
                        );
                      })}
                    </Box>
                  </Box>
                ))}
              </Box>
            </Paper>
          ))}
        </Stack>
      ) : (
      <Box 
        sx={{ 
          display: 'grid', 
          gridTemplateColumns: {
            xs: 'repeat(2, minmax(0, 1fr))',
            sm: 'repeat(3, minmax(0, 1fr))',
            md: 'repeat(5, minmax(0, 1fr))',
            lg: 'repeat(7, minmax(0, 1fr))',
            xl: 'repeat(7, minmax(0, 1fr))',
          }, 
          gap: 1.5 
        }}
      >
        {filteredRooms.map((room) => {
          const info = getRoomStatusInfo(room);
          const cardFill = getRoomCardFill(info.computedStatus);
          const isSelected = selectedRoomIds.has(String(room.id));
          const cardEl = (
            <RoomCard
              key={room.id}
              room={room}
              computedStatus={info.computedStatus}
              statusLabel={getLocalizedStatusShortLabel(t, info.computedStatus)}
              booking={info.booking}
              reservedBooking={info.reservedBooking}
              hasReservationForToday={info.hasReservationForToday}
              isOccupied={info.isOccupied}
              isReservedToday={info.isReservedToday}
              isAwaitingPayment={info.isAwaitingPayment}
              isComplimentary={info.isComplimentary}
              overdueDays={overdueDaysByRoom.get(room.id)}
              cardFill={cardFill}
              onMenuOpen={handleMenuOpen}
              onEditNotes={handleEditNotes}
              onEditBookingNotes={handleEditBookingNotes}
              onCheckOut={handleCheckOut}
              onChangeRoom={handleChangeRoom}
              onCheckIn={handleCheckIn}
              onNewBooking={openUnifiedBooking}
              onMarkAvailable={handleMarkAvailable}
            />
          );
          if (!selectionMode) return cardEl;
          return (
            <Box key={room.id} sx={{ position: 'relative' }}>
              <Checkbox
                size="small"
                checked={isSelected}
                onChange={() => handleToggleRoomSelection(String(room.id))}
                onClick={(e) => e.stopPropagation()}
                slotProps={{ input: { 'aria-label': t('bulk.selectRoomAria', { room: room.room_number }) } }}
                sx={{
                  position: 'absolute',
                  top: 4,
                  right: 4,
                  zIndex: 2,
                  bgcolor: 'background.paper',
                  borderRadius: 1,
                  p: 0.25,
                }}
              />
              {cardEl}
            </Box>
          );
        })}
      </Box>
      )}
      </Paper>
      <RoomBlocksPanel
        canManage={hasPermission('rooms:update')}
        onOpenCreateBlock={(roomId) => {
          setRoomBlockInitialRoomId(roomId ?? null);
          setRoomBlockModalOpen(true);
        }}
        onBlocksChanged={loadData}
      />
      {/* Context Menu */}
      <RoomContextMenu
        menuPosition={menuPosition}
        onClose={handleMenuClose}
        room={selectedRoom}
        getStatusInfo={getRoomStatusInfo}
        getMenuLayout={getMenuLayout}
        formatCurrency={formatCurrency}
      />
      <Dialog
        open={overdueCheckoutDialogOpen}
        onClose={() => setOverdueCheckoutDialogOpen(false)}
        maxWidth="md"
        fullWidth
      >
        <DialogTitle>{t('overdue.title')}</DialogTitle>
        <DialogContent dividers>
          {overdueCheckoutBookings.length === 0 ? (
            <Box sx={{ py: 4, textAlign: 'center' }}>
              <CheckCircleIcon color="success" sx={{ fontSize: 36, mb: 1 }} />
              <Typography variant="subtitle1" sx={{ fontWeight: 800 }}>
                {t('overdue.emptyTitle')}
              </Typography>
              <Typography variant="body2" sx={{
                color: "text.secondary"
              }}>
                {t('overdue.emptyBody')}
              </Typography>
            </Box>
          ) : (
            <Stack spacing={1.25}>
              {overdueCheckoutBookings.map((booking) => {
                const room = roomById.get(String(booking.room_id));
                const overdueDays = getOverdueDays(booking.check_out_date, todayIso);
                const bookingRef = booking.invoice_number || booking.folio_number || booking.booking_number || `#${booking.id}`;

                return (
                  <Paper
                    key={booking.id}
                    variant="outlined"
                    sx={{
                      p: 1.5,
                      display: 'grid',
                      gridTemplateColumns: { xs: '1fr', md: 'minmax(0, 1fr) auto' },
                      gap: 1.25,
                      alignItems: 'center',
                      borderColor: 'warning.light',
                      bgcolor: alpha(theme.palette.warning.main, 0.05),
                    }}
                  >
                    <Box sx={{ minWidth: 0 }}>
                      <Stack
                        direction="row"
                        spacing={1}
                        useFlexGap
                        sx={{
                          flexWrap: "wrap",
                          alignItems: "center",
                          mb: 0.75
                        }}>
                        <Chip
                          size="small"
                          color="warning"
                          label={t('overdue.daysOverdue', { count: overdueDays })}
                          sx={{ fontWeight: 800 }}
                        />
                        <Chip
                          size="small"
                          variant="outlined"
                          label={bookingRef}
                          sx={{ fontWeight: 700 }}
                        />
                      </Stack>
                      <Typography variant="subtitle2" sx={{ fontWeight: 900 }}>
                        {t('overdue.roomGuest', { room: booking.room_number || room?.room_number || booking.room_id, guest: booking.guest_name || t('overdue.unknownGuest') })}
                      </Typography>
                      <Typography variant="body2" sx={{
                        color: "text.secondary"
                      }}>
                        {t('overdue.stay', { checkIn: formatReviewDate(booking.check_in_date), checkOut: formatReviewDate(booking.check_out_date) })}
                      </Typography>
                    </Box>
                    <Stack direction={{ xs: 'column', sm: 'row' }} spacing={1}>
                      <Button
                        variant="outlined"
                        color="warning"
                        startIcon={<ExtendIcon />}
                        onClick={() => handleReviewUpdateCheckout(booking)}
                      >
                        {t('overdue.extendCheckout')}
                      </Button>
                      <Button
                        variant="contained"
                        color="error"
                        startIcon={<LogoutIcon />}
                        onClick={() => handleReviewCheckout(booking)}
                      >
                        {t('overdue.checkOut')}
                      </Button>
                    </Stack>
                  </Paper>
                );
              })}
            </Stack>
          )}
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setOverdueCheckoutDialogOpen(false)}>{t('common:actions.close')}</Button>
        </DialogActions>
      </Dialog>
      {/* Extend Checkout Date Dialog */}
      <UpdateCheckoutDateDialog
        open={updateCheckoutDialogOpen}
        onClose={() => setUpdateCheckoutDialogOpen(false)}
        booking={updateCheckoutBooking}
        onSuccess={() => {
          showSnackbar(t('notifications.checkoutExtended'), 'success');
          loadData();
        }}
      />
      {/* Change Room Dialog */}
      <ChangeRoomDialog
        open={changeRoomDialogOpen}
        onClose={() => !changingRoom && setChangeRoomDialogOpen(false)}
        onCancel={() => setChangeRoomDialogOpen(false)}
        currentRoom={selectedRoom}
        rooms={rooms}
        selectedNewRoom={newSelectedRoom}
        onSelectNewRoom={setNewSelectedRoom}
        customRate={changeRoomCustomRate}
        onCustomRateChange={setChangeRoomCustomRate}
        currencySymbol={currencySymbol}
        changing={changingRoom}
        onConfirm={handleConfirmRoomChange}
      />
      {/* Unified Booking Modal */}
      <UnifiedBookingModal
        open={unifiedBookingOpen}
        onClose={handleUnifiedBookingClose}
        room={selectedRoom}
        initialBookingType={unifiedBookingType}
        onSuccess={handleUnifiedBookingSuccess}
        onError={handleUnifiedBookingError}
        onBookingCreated={handleUnifiedBookingCreated}
        onRefreshData={loadData}
      />
      {/* Check Out Dialog with Invoice (shared flow; no read-only receipt here) */}
      <CheckoutInvoiceModals flow={checkoutFlow} withReceipt={false} />
      {/* Room History Dialog - Enhanced */}
      <RoomHistoryDialog
        open={historyDialogOpen}
        onClose={() => setHistoryDialogOpen(false)}
        room={selectedRoom}
        loading={loadingHistory}
        history={roomHistory}
        currentBooking={selectedRoom ? roomBookings.get(selectedRoom.id) : undefined}
        onViewGuestDetails={handleViewGuestDetails}
      />
      {/* Room Properties Dialog - Placeholder */}
      <RoomDetailsDialog
        open={roomDetailsDialogOpen}
        onClose={() => setRoomDetailsDialogOpen(false)}
        room={selectedRoom}
        formatCurrency={formatCurrency}
        allRooms={rooms}
        canUpdateRoom={canUpdateRooms}
        canManageAmenities={canManageAmenities}
        onSelectRoom={(nextRoom) => setSelectedRoom(nextRoom)}
        onRoomsChanged={loadData}
      />
      {/* Edit Room Notes Dialog */}
      <RoomNotesDialog
        open={notesDialogOpen}
        onClose={closeRoomNotes}
        roomNumber={notesRoom?.room_number}
        notes={editingNotes}
        onNotesChange={setEditingNotes}
        onSave={saveRoomNotes}
        saving={savingNotes}
      />
      <RoomStatusUpdateDialog
        open={roomStatusDialogOpen}
        room={selectedRoom}
        onClose={() => setRoomStatusDialogOpen(false)}
        onSubmit={handleSaveRoomStatus}
      />
      {/* Booking Notes Edit Dialog */}
      <BookingNotesDialog
        open={bookingNotesDialogOpen}
        onClose={closeBookingNotes}
        booking={bookingNotesEditBooking}
        notes={editedBookingNotes}
        onNotesChange={setEditedBookingNotes}
        cleaningPreference={editedCleaningPreference}
        onCleaningPreferenceChange={setEditedCleaningPreference}
        onSave={handleSaveBookingNotes}
        saving={savingBookingNotes}
      />
      {/* Upcoming Bookings Dialog */}
      <UpcomingBookingsDialog
        open={upcomingBookings.open}
        onClose={upcomingBookings.close}
        roomNumber={selectedRoom?.room_number}
        loading={upcomingBookings.loading}
        bookings={upcomingBookings.bookings}
        formatCurrency={formatCurrency}
        onViewAllInBookings={() => navigate(`/bookings?room=${selectedRoom?.room_number}`)}
        onCheckInBooking={(booking) => {
          upcomingBookings.close();
          reservedCheckIn.openWithBooking(booking);
        }}
      />
      {/* Reserved Check-In Dialog - Streamlined check-in for reserved rooms */}
      <ReservedCheckInDialog
        open={reservedCheckIn.dialogOpen}
        onClose={reservedCheckIn.close}
        onCancel={reservedCheckIn.cancel}
        booking={reservedCheckIn.booking}
        formatCurrency={formatCurrency}
        currencySymbol={currencySymbol}
        paymentMethods={PAYMENT_METHODS}
        paymentChoice={reservedCheckIn.paymentChoice}
        onPaymentChoiceChange={reservedCheckIn.setPaymentChoice}
        paymentMethod={reservedCheckIn.paymentMethod}
        onPaymentMethodChange={reservedCheckIn.setPaymentMethod}
        amountPaid={reservedCheckIn.amountPaid}
        onAmountPaidChange={reservedCheckIn.setAmountPaid}
        depositChoice={reservedCheckIn.depositChoice}
        onDepositChoiceChange={reservedCheckIn.setDepositChoice}
        depositMethod={reservedCheckIn.depositMethod}
        onDepositMethodChange={reservedCheckIn.setDepositMethod}
        depositAmount={reservedCheckIn.depositAmount}
        onDepositAmountChange={reservedCheckIn.setDepositAmount}
        waiveReason={reservedCheckIn.waiveReason}
        onWaiveReasonChange={reservedCheckIn.setWaiveReason}
        icNumber={reservedCheckIn.icNumber}
        onIcNumberChange={reservedCheckIn.setIcNumber}
        phone={reservedCheckIn.phone}
        onPhoneChange={reservedCheckIn.setPhone}
        processing={reservedCheckIn.processing}
        onCheckIn={reservedCheckIn.checkIn}
        vipStatus={reservedCheckIn.advisory?.vip_status}
        isBlacklisted={Boolean(reservedCheckIn.advisory?.is_blacklisted)}
        blacklistReason={reservedCheckIn.advisory?.blacklist_reason}
        canOverrideDnr={reservedCheckIn.canOverrideDnr}
        dnrOverrideReason={reservedCheckIn.dnrOverrideReason}
        onDnrOverrideReasonChange={reservedCheckIn.setDnrOverrideReason}
        dnrBlockedMessage={reservedCheckIn.dnrBlockedMessage}
      />
      {/* Guest Details Dialog with Tabs */}
      <GuestDetailsDialog
        open={guestCreditsWorkflow.dialogOpen}
        onClose={guestCreditsWorkflow.close}
        guest={guestCreditsWorkflow.selectedGuest}
        tab={guestCreditsWorkflow.tab}
        onTabChange={guestCreditsWorkflow.changeTab}
        guestCredits={guestCreditsWorkflow.guestCredits}
        loadingCredits={guestCreditsWorkflow.loadingCredits}
        creditsBookingSuccess={guestCreditsWorkflow.creditsBookingSuccess}
        creditsBookingForm={guestCreditsWorkflow.creditsBookingForm}
        availableRoomsForCredits={guestCreditsWorkflow.availableRoomsForCredits}
        roomBlockedDates={guestCreditsWorkflow.roomBlockedDates}
        selectedComplimentaryDates={guestCreditsWorkflow.selectedComplimentaryDates}
        bookingWithCredits={guestCreditsWorkflow.bookingWithCredits}
        getCreditsBookingDates={guestCreditsWorkflow.getCreditsBookingDates}
        getTotalCreditsForRoom={guestCreditsWorkflow.getTotalCreditsForRoom}
        isDateBlocked={guestCreditsWorkflow.isDateBlocked}
        onCheckInFromCreditsBooking={guestCreditsWorkflow.checkInFromCreditsBooking}
        onBookAnother={guestCreditsWorkflow.bookAnother}
        onCheckInDateChange={guestCreditsWorkflow.changeCheckInDate}
        onCheckOutDateChange={guestCreditsWorkflow.changeCheckOutDate}
        onRoomChange={guestCreditsWorkflow.changeRoom}
        onAdultsChange={guestCreditsWorkflow.changeAdults}
        onChildrenChange={guestCreditsWorkflow.changeChildren}
        onSelectAllAvailable={guestCreditsWorkflow.selectAllAvailable}
        onToggleDate={guestCreditsWorkflow.toggleDate}
        onBookWithCredits={guestCreditsWorkflow.bookWithCreditsAndCheckIn}
      />
      {/* Mark as Complimentary Dialog */}
      <MarkComplimentaryDialog
        open={complimentaryDialogOpen}
        onClose={() => !markingComplimentary && setComplimentaryDialogOpen(false)}
        onCancel={() => setComplimentaryDialogOpen(false)}
        booking={selectedBooking}
        room={selectedRoom}
        currencySymbol={currencySymbol}
        reason={complimentaryReason}
        onReasonChange={setComplimentaryReason}
        processing={markingComplimentary}
        onConfirm={handleConfirmMarkComplimentary}
      />
      <RoomBlockModal
        open={roomBlockModalOpen}
        onClose={() => setRoomBlockModalOpen(false)}
        rooms={rooms}
        initialRoomId={roomBlockInitialRoomId}
        onSuccess={loadData}
      />
    </Box>
  );
};

export default RoomManagementPage;
