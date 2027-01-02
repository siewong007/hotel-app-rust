import React, { useEffect, useState, useRef, useLayoutEffect } from 'react';
import {
  Grid,
  Card,
  CardContent,
  Typography,
  Box,
  Alert,
  Chip,
  Paper,
  CircularProgress,
  Tooltip,
  IconButton,
  Divider,
  Badge,
  Button,
  Dialog,
  DialogTitle,
  DialogContent,
  DialogActions,
  TextField,
  MenuItem,
  FormControl,
  InputLabel,
  Select,
  InputAdornment,
  ToggleButton,
  ToggleButtonGroup,
} from '@mui/material';
import {
  Hotel as HotelIcon,
  CheckCircle as CheckInIcon,
  ExitToApp as CheckOutIcon,
  CleaningServices as CleaningIcon,
  Build as MaintenanceIcon,
  Block as OccupiedIcon,
  EventAvailable as AvailableIcon,
  Warning as WarningIcon,

  CalendarToday as CalendarIcon,
  Close as CloseIcon,
  Refresh as RefreshIcon,
  Payment as PaymentIcon,
  MoneyOff as MoneyOffIcon,
  Login as LoginIcon,
  Search as SearchIcon,
} from '@mui/icons-material';
import { BookingsService, GuestsService, RoomsService } from '../../../api';

import { useAuth } from '../../../auth/AuthContext';
import { BookingWithDetails, Guest, Booking } from '../../../types';
import { errorMessage } from '../../../utils';
import { isPositiveMoney, subtractMoney, toMoneyNumber } from '../../../utils/money';
import { dateFormatter, statusLabel } from '../../../i18n';
import { Room, BookingUpdateRequest, CheckInRequest } from '../../../types';
import { useCurrency } from '../../../hooks/useCurrency';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { Link, useNavigate } from '../../../router';
import { NewReservationsStrip } from './NewReservationsStrip';
import { PinnedHandoversStrip } from './PinnedHandoversStrip';
import { getHotelSetting, getHotelSettings } from '../../../utils/hotelSettings';
import { getBookingChannelInfo } from '../../bookings/utils/bookingChannel';
import RoomEventDialog from '../../rooms/components/RoomEventDialog';
import { LogoLoader } from '../../../components';
import CollapsibleSection from '../../../components/common/CollapsibleSection';
import StatusChip from '../../../components/common/StatusChip';
import { formatHoldRange, isArrivalHoldVisible, selectSoonestHoldingBooking } from '../../rooms/utils/roomManagementUtils';
import { hotelMinutesOfDay, parseLocalDate, toHotelDateString } from '../../../utils/date';
import { isRoomHoldingReservationStatus } from '../../../constants/booking.constants';
import { MobileCardRow } from '../../../components/data-table/MobileCardRow';
import { ResponsiveTabs } from '../../../components/common/ResponsiveTabs';
import StatStrip from '../../../components/common/StatStrip';
import { useTranslation } from '../../../i18n/useTranslation';

interface RoomStatus {
  // Room.id is a UUID string in the API; the old `number` only typechecked
  // because the source array was any[].
  id: string;
  room_number: string;
  room_type: string;
  status: 'available' | 'occupied' | 'cleaning' | 'maintenance' | 'reserved' | 'reserved_dirty' | 'out_of_order' | 'dirty';
  available: boolean;
  current_guest?: string;
  check_in_date?: string;
  check_out_date?: string;
  next_check_in?: string;
  booking_id?: string;
  // Status metadata dates
  maintenance_start_date?: string;
  maintenance_end_date?: string;
  cleaning_start_date?: string;
  cleaning_end_date?: string;
  reserved_start_date?: string;
  reserved_end_date?: string;
  status_notes?: string;
}

interface TodayActivity {
  check_ins: number;
  check_outs: number;
  arrivals: Array<{
    booking_id: string;
    status: string;
    room_number: string;
    guest_name: string;
    time: string;
  }>;
  departures: Array<{
    booking_id: string;
    status: string;
    room_number: string;
    guest_name: string;
    time: string;
  }>;
}

type BookingWithDay = BookingWithDetails & {
  checkInDay: string;
  checkOutDay: string;
};

/**
 * Phone room list replaces the tile grid with one collapsible section per
 * room status (the same statuses the desktop legend enumerates). Statuses
 * that need front-desk action come first and stay expanded; routine
 * statuses start collapsed so the page opens short.
 */
const PHONE_ROOM_SECTIONS: ReadonlyArray<{
  status: RoomStatus['status'];
  needsAttention: boolean;
}> = [
  { status: 'reserved', needsAttention: true }, // arrivals due → check-in action
  { status: 'dirty', needsAttention: true },
  { status: 'reserved_dirty', needsAttention: true },
  { status: 'cleaning', needsAttention: true },
  { status: 'maintenance', needsAttention: true },
  { status: 'out_of_order', needsAttention: true },
  { status: 'occupied', needsAttention: false },
  { status: 'available', needsAttention: false },
];

const ReceptionistDashboard: React.FC = () => {
  const { t } = useTranslation('bookings');
  const isPhone = useIsPhone();
  const navigate = useNavigate();
  const { hasRole } = useAuth();
  const isReceptionist = hasRole('receptionist') || hasRole('manager') || hasRole('admin');
  const hasLoadedRef = useRef(false);

  const [rooms, setRooms] = useState<RoomStatus[]>([]);
  const [todayActivity, setTodayActivity] = useState<TodayActivity>({
    check_ins: 0,
    check_outs: 0,
    arrivals: [],
    departures: [],
  });
  const [loading, setLoading] = useState(true);
  const [newReservationsRefresh, setNewReservationsRefresh] = useState(0);
  const [gridStatusFilter, setGridStatusFilter] = useState<'all' | 'available' | 'occupied' | 'reserved' | 'cleaning' | 'maintenance'>('all');
  const [gridSearch, setGridSearch] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [statusDialogOpen, setStatusDialogOpen] = useState(false);
  const [selectedRoom, setSelectedRoom] = useState<RoomStatus | null>(null);
  const [checkinModalOpen, setCheckinModalOpen] = useState(false);
  const [checkinBooking, setCheckinBooking] = useState<any>(null);
  const [processingCheckIn, setProcessingCheckIn] = useState(false);
  const [checkInError, setCheckInError] = useState<string | null>(null);
  const [phoneTab, setPhoneTab] = useState<'today' | 'rooms'>('today');
  const [ciPaymentChoice, setCiPaymentChoice] = useState<'pay_now' | 'pay_later'>('pay_later');
  const [ciPaymentMethod, setCiPaymentMethod] = useState('Cash');
  const [ciAmountPaid, setCiAmountPaid] = useState(0);
  const [ciDepositChoice, setCiDepositChoice] = useState<'receive' | 'waive'>('receive');
  const [ciDepositAmount, setCiDepositAmount] = useState(0);
  const [ciDepositMethod, setCiDepositMethod] = useState('Cash');
  const [ciWaiveReason, setCiWaiveReason] = useState('');
  // IC is collected at check-in (optional at booking creation); phone optional.
  const [ciIcNumber, setCiIcNumber] = useState('');
  const [ciPhone, setCiPhone] = useState('');
  const { format: formatCurrency, symbol: currencySymbol } = useCurrency();
  const PAYMENT_METHODS = getHotelSettings().payment_methods;

  const loadDashboardData = async () => {
    try {
      setLoading(true);
      setError(null);

      // Fetch rooms and bookings data
      // Everything derived below — current occupancy, today's arrivals and
      // departures, each room's next reservation — depends only on bookings
      // that touch today or later. Fetching the whole table pulled 2,584
      // non-voided rows across six sequential pages on every load; the window
      // returns 51 in one page with every derived value unchanged.
      const [roomsData, bookingsData] = await Promise.all([
        RoomsService.getAllRooms(),
        BookingsService.getCurrentAndUpcomingBookings(),
      ]) as [Room[], BookingWithDetails[]];

      // "Today" is the hotel business day, not the browser's — booking dates
      // arrive as YYYY-MM-DD so plain string comparison orders them correctly.
      const now = new Date();
      const todayStr = toHotelDateString(now);
      // A reservation holds its room from its arrival day only, and on that
      // day only once the hotel's new-reservation time has passed — the same
      // rule as the room grid and the New reservations strip.
      const minutesNow = hotelMinutesOfDay(now);
      const visibleFrom = getHotelSetting('new_reservation_visible_time');

      const bookingsWithDays: BookingWithDay[] = bookingsData.map((booking) => ({
        ...booking,
        checkInDay: toHotelDateString(booking.check_in_date),
        checkOutDay: toHotelDateString(booking.check_out_date),
      }));

      const bookingsByRoom = new Map<string, BookingWithDay[]>();
      const todayCheckIns: BookingWithDay[] = [];
      const todayCheckOuts: BookingWithDay[] = [];

      bookingsWithDays.forEach((booking) => {
        const roomId = String(booking.room_id);
        const roomBookings = bookingsByRoom.get(roomId);
        if (roomBookings) {
          roomBookings.push(booking);
        } else {
          bookingsByRoom.set(roomId, [booking]);
        }

        if (booking.status !== 'voided' && booking.checkInDay === todayStr) {
          todayCheckIns.push(booking);
        }
        if (booking.status !== 'voided' && booking.checkOutDay === todayStr) {
          todayCheckOuts.push(booking);
        }
      });

      // Process rooms with their current status
      const processedRooms: RoomStatus[] = roomsData.map((room) => {
        const roomBookings = bookingsByRoom.get(String(room.id)) || [];

        // Find active booking for this room
        // Find current occupancy (checked-in guest)
        const currentOccupancy = roomBookings.find((booking) => {
          // Occupied if status is checked_in AND dates overlap today
          return (
            booking.status === 'checked_in' &&
            booking.checkInDay <= todayStr &&
            booking.checkOutDay >= todayStr
          );
        });

        // Arrival due now (not yet checked in): a room-holding reservation
        // whose stay covers today and whose arrival hold is visible. Stays
        // that start on a later day never mark the room reserved; they show
        // as the next check-in and on the timeline.
        const todayArrival = roomBookings.find((booking) => (
          isRoomHoldingReservationStatus(booking.status) &&
          booking.checkOutDay >= todayStr &&
          isArrivalHoldVisible(booking.checkInDay, todayStr, minutesNow, visibleFrom)
        ));

        // Find next reservation
        let nextBooking: BookingWithDay | undefined;
        roomBookings.forEach((booking) => {
          if (booking.status !== 'confirmed' || booking.checkInDay <= todayStr) return;
          if (!nextBooking || booking.checkInDay < nextBooking.checkInDay) {
            nextBooking = booking;
          }
        });

        let status: RoomStatus['status'] = 'available';
        let currentGuest: string | undefined;
        let checkInDate: string | undefined;
        let checkOutDate: string | undefined;
        let nextCheckIn: string | undefined;
        let bookingId: string | undefined;

        // Housekeeping / occupancy states from the backend are authoritative.
        // A stored `reserved` / `reserved_dirty` is only a hold while an
        // arrival is due: without one it reads available / dirty.
        if (room.status && ['maintenance', 'cleaning', 'out_of_order', 'occupied', 'dirty'].includes(room.status)) {
          status = room.status as RoomStatus['status'];
          // If occupied, also get the guest details from current booking
          if (room.status === 'occupied' && currentOccupancy) {
            currentGuest = currentOccupancy.guest_name;
            checkInDate = currentOccupancy.check_in_date;
            checkOutDate = currentOccupancy.check_out_date;
            bookingId = String(currentOccupancy.id);
          }
        }
        else if (room.status === 'reserved_dirty') {
          status = todayArrival ? 'reserved_dirty' : 'dirty';
        }
        // Check current occupancy (checked-in guest)
        else if (currentOccupancy) {
          status = 'occupied';
          currentGuest = currentOccupancy.guest_name;
          checkInDate = currentOccupancy.check_in_date;
          checkOutDate = currentOccupancy.check_out_date;
          bookingId = String(currentOccupancy.id);
        }
        // Arrival due (awaiting check-in)
        else if (todayArrival) {
          status = 'reserved';
          currentGuest = todayArrival.guest_name;
          checkInDate = todayArrival.check_in_date;
          checkOutDate = todayArrival.check_out_date;
          bookingId = String(todayArrival.id);
        }
        // Fallback: unavailable with no status at all — assume maintenance.
        // (`available === false` alone also means "has a future booking", so
        // it must not turn a room with a later stay into maintenance.)
        else if (room.available === false && !room.status) {
          status = 'maintenance';
        }

        if (nextBooking) {
          nextCheckIn = nextBooking.check_in_date;
        }

        // Attach the arriving stay to a reserved / reserved_dirty tile from the
        // bookings already loaded — don't invent dates when there is none.
        if (status === 'reserved' || status === 'reserved_dirty') {
          const holding = todayArrival
            ?? selectSoonestHoldingBooking(roomBookings, room.id, parseLocalDate(todayStr));
          if (holding?.check_in_date && holding.check_out_date) {
            checkInDate = checkInDate || holding.check_in_date;
            checkOutDate = checkOutDate || holding.check_out_date;
            currentGuest = currentGuest || holding.guest_name;
            bookingId = bookingId || String(holding.id);
          }
        }

        return {
          id: room.id,
          room_number: room.room_number,
          room_type: room.room_type,
          status,
          available: room.available,
          current_guest: currentGuest,
          check_in_date: checkInDate,
          check_out_date: checkOutDate,
          next_check_in: nextCheckIn,
          booking_id: bookingId,
          // Status metadata dates
          maintenance_start_date: room.maintenance_start_date,
          maintenance_end_date: room.maintenance_end_date,
          cleaning_start_date: room.cleaning_start_date,
          cleaning_end_date: room.cleaning_end_date,
          reserved_start_date: room.reserved_start_date,
          reserved_end_date: room.reserved_end_date,
          status_notes: room.status_notes,
        };
      });

      const roomNumberById = new Map(
        processedRooms.map((room) => [String(room.id), room.room_number])
      );

      setRooms(processedRooms);
      setTodayActivity({
        check_ins: todayCheckIns.length,
        check_outs: todayCheckOuts.length,
        arrivals: todayCheckIns.slice(0, 5).map((b) => ({
          booking_id: String(b.id),
          status: b.status,
          room_number: roomNumberById.get(String(b.room_id)) || t('dashboard:frontDesk.notAvailable'),
          guest_name: b.guest_name,
          time: b.check_in_date,
        })),
        departures: todayCheckOuts.slice(0, 5).map((b) => ({
          booking_id: String(b.id),
          status: b.status,
          room_number: roomNumberById.get(String(b.room_id)) || t('dashboard:frontDesk.notAvailable'),
          guest_name: b.guest_name,
          time: b.check_out_date,
        })),
      });

      setLoading(false);
    } catch (err) {
      console.error('Failed to load dashboard data:', err);
      setError(errorMessage(err, t('dashboard:frontDesk.errors.loadFailed')));
      setLoading(false);
    }
  };

  const handleCheckInFromRoom = async (bookingId: string) => {
    try {
      setLoading(true);
      const booking = await BookingsService.getBookingById(bookingId);
      const totalAmt = toMoneyNumber(booking.total_amount);
      const remainingDue =
        booking.balance_due !== undefined && booking.balance_due !== null
          ? Math.max(0, toMoneyNumber(booking.balance_due))
          : Math.max(0, subtractMoney(totalAmt, toMoneyNumber(booking.total_paid)));
      const alreadyPaid = booking.payment_status === 'paid' || !isPositiveMoney(remainingDue);
      const settingsDeposit = getHotelSettings().deposit_amount;
      setCheckInError(null);
      setCheckinBooking(booking);
      setCiPaymentChoice('pay_later');
      setCiPaymentMethod(booking.payment_method || 'Cash');
      setCiAmountPaid(alreadyPaid ? 0 : remainingDue);
      setCiDepositChoice('receive');
      setCiDepositAmount(settingsDeposit);
      setCiDepositMethod('Cash');
      setCiWaiveReason('');
      setCiIcNumber('');
      setCiPhone('');
      setCheckinModalOpen(true);
      setLoading(false);

      // Back-fill IC / phone from the guest profile (booking summary omits IC).
      if (booking.guest_id !== undefined && booking.guest_id !== null) {
        GuestsService.getGuest(booking.guest_id)
          .then((guest) => {
            setCiIcNumber((current) => (current.trim() ? current : guest.ic_number || ''));
            setCiPhone((current) => (current.trim() ? current : guest.phone || ''));
          })
          .catch(() => { /* leave for manual entry */ });
      }
    } catch (err) {
      console.error('Failed to load check-in data:', err);
      setError(errorMessage(err, t('dashboard:frontDesk.errors.loadCheckInFailed')));
      setLoading(false);
    }
  };

  const handleConfirmCheckIn = async () => {
    if (!checkinBooking) return;
    setCheckInError(null);
    if (!ciIcNumber.trim()) {
      setCheckInError(t('checkIn.icRequiredError'));
      return;
    }
    if (ciDepositChoice === 'receive' && Number(ciDepositAmount) <= 0) {
      setCheckInError(t('checkIn.depositRequiredError'));
      return;
    }
    try {
      setProcessingCheckIn(true);
      const bookingUpdate: BookingUpdateRequest = {};
      if (ciDepositChoice === 'receive') {
        bookingUpdate.deposit_paid = true;
        bookingUpdate.deposit_amount = toMoneyNumber(ciDepositAmount);
        bookingUpdate.payment_note = `Deposit received (${ciDepositMethod})`;
        bookingUpdate.deposit_payment_method = ciDepositMethod;
      } else {
        bookingUpdate.deposit_paid = false;
        bookingUpdate.deposit_amount = 0;
        bookingUpdate.payment_note = `Deposit waived: ${ciWaiveReason}`;
      }
      const checkinPayload: CheckInRequest = {
        guest_update: {
          ic_number: ciIcNumber.trim(),
          ...(ciPhone.trim() ? { phone: ciPhone.trim() } : {}),
        },
        booking_update: bookingUpdate,
      };
      if (!ciIsAlreadyPaid && ciPaymentChoice === 'pay_now' && isPositiveMoney(ciAmountPaid)) {
        checkinPayload.payment_record = {
          amount: toMoneyNumber(ciAmountPaid),
          payment_method: ciPaymentMethod,
          payment_type: 'booking',
          notes: 'Payment collected at check-in',
        };
      }
      await BookingsService.checkInGuest(String(checkinBooking.id), checkinPayload);
      setCheckinModalOpen(false);
      setCheckinBooking(null);
      loadDashboardData();
    } catch (err) {
      setCheckInError(errorMessage(err, t('checkIn.failed')));
    } finally {
      setProcessingCheckIn(false);
    }
  };

  // Shared by the desktop tiles and the phone rows: a reserved room whose
  // check-in is due goes straight to the check-in modal; every other room
  // opens the room event dialog.
  const handleRoomClick = (room: RoomStatus) => {
    if (room.status === 'reserved' && room.booking_id && room.check_in_date) {
      const todayKey = toHotelDateString(new Date());
      const checkInKey = room.check_in_date.split('T')[0];

      // If check-in date is today or past, open check-in modal
      if (checkInKey && todayKey && checkInKey <= todayKey) {
        handleCheckInFromRoom(room.booking_id);
        return;
      }
    }

    // Otherwise, open status dialog
    setSelectedRoom(room);
    setStatusDialogOpen(true);
  };

  // Ref-indirected: the loader reads broad component state, so memoizing it
  // would cascade; the guard ref already pins this to a single load.
  const loadDashboardDataRef = useRef(loadDashboardData);
  useLayoutEffect(() => {
    loadDashboardDataRef.current = loadDashboardData;
  });
  useEffect(() => {
    if (isReceptionist && !hasLoadedRef.current) {
      hasLoadedRef.current = true;
      void loadDashboardDataRef.current();
    }
  }, [isReceptionist]);

  const getRoomStatusColor = (room: RoomStatus) => {
    // Occupied (checked-in guest) → Amber
    if (room.status === 'occupied') {
      return 'var(--hotel-warning)';
    }

    // Reserved → Blue
    if (room.status === 'reserved') {
      return 'var(--hotel-info)';
    }

    // Cleaning → Blue
    if (room.status === 'cleaning') {
      return 'var(--hotel-info)';
    }

    // Dirty → Orange
    if (room.status === 'dirty') {
      return 'var(--hotel-orange)';
    }

    // Reserved / Dirty → Violet
    if (room.status === 'reserved_dirty') {
      return 'var(--hotel-violet)';
    }

    // Maintenance → Red
    if (room.status === 'maintenance') {
      return 'var(--hotel-danger)';
    }

    // Out of Order (Unavailable) → Grey
    if (room.status === 'out_of_order') {
      return 'var(--hotel-neutral)';
    }

    // Available → Green
    if (room.status === 'available') {
      return 'var(--hotel-success)';
    }

    return 'var(--hotel-neutral)';
  };

  const getRoomStatusIcon = (status: RoomStatus['status']) => {
    switch (status) {
      case 'available':
        return <AvailableIcon sx={{ fontSize: 32, color: 'inherit' }} />;
      case 'occupied':
        return <OccupiedIcon sx={{ fontSize: 32, color: 'inherit' }} />;
      case 'reserved':
        return <CalendarIcon sx={{ fontSize: 32, color: 'inherit' }} />;
      case 'reserved_dirty':
      case 'dirty':
      case 'cleaning':
        return <CleaningIcon sx={{ fontSize: 32, color: 'inherit' }} />;
      case 'maintenance':
        return <MaintenanceIcon sx={{ fontSize: 32, color: 'inherit' }} />;
      default:
        return <HotelIcon sx={{ fontSize: 32, color: 'inherit' }} />;
    }
  };

  const getStatusLabel = (status: RoomStatus['status']) => statusLabel(t, 'room', status);

  const fmtDayName = (v: string | Date) =>
    dateFormatter({ weekday: 'short', month: 'short', day: 'numeric' }).format(new Date(v));
  const fmtShortDate = (v: string | Date) =>
    dateFormatter({ month: 'short', day: 'numeric' }).format(new Date(v));
  const fmtDateTime = (v: string | Date) =>
    dateFormatter({ month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit' }).format(new Date(v));

  if (!isReceptionist) {
    return (
      <Alert severity="warning">
        {t('dashboard:frontDesk.accessDenied')}
      </Alert>
    );
  }

  if (loading) {
    return <LogoLoader variant="page" minHeight={400} />;
  }

  if (error) {
    return (
      <Alert severity="error" sx={{ mt: 2 }}>
        {error}
      </Alert>
    );
  }

  const roomStatusCounts = rooms.reduce(
    (counts, room) => {
      counts[room.status] = (counts[room.status] || 0) + 1;
      return counts;
    },
    {} as Partial<Record<RoomStatus['status'], number>>
  );
  const availableRooms = roomStatusCounts.available || 0;
  const occupiedRooms = roomStatusCounts.occupied || 0;
  const reservedRooms = roomStatusCounts.reserved || 0;
  const maintenanceRooms = roomStatusCounts.maintenance || 0;
  const occupancyRate = rooms.length > 0 ? ((occupiedRooms / rooms.length) * 100).toFixed(1) : '0';

  const normalizedGridSearch = gridSearch.trim().toLowerCase();
  const filteredOverviewRooms = rooms.filter((room) => {
    if (gridStatusFilter !== 'all') {
      if (gridStatusFilter === 'cleaning') {
        if (!['cleaning', 'dirty', 'reserved_dirty'].includes(room.status)) return false;
      } else if (gridStatusFilter === 'reserved') {
        if (!['reserved', 'reserved_dirty'].includes(room.status)) return false;
      } else if (room.status !== gridStatusFilter) {
        return false;
      }
    }
    if (normalizedGridSearch) {
      const matchesRoom = room.room_number.toLowerCase().includes(normalizedGridSearch);
      const matchesType = (room.room_type || '').toLowerCase().includes(normalizedGridSearch);
      const matchesGuest = (room.current_guest || '').toLowerCase().includes(normalizedGridSearch);
      if (!matchesRoom && !matchesType && !matchesGuest) return false;
    }
    return true;
  });

  // Online reservations are settled on the booking platform; the backend
  // auto-records a payment for the outstanding balance when `source === 'online'`.
  const ciIsOnlineReservation = (checkinBooking?.source || '').trim().toLowerCase() === 'online';
  const ciRemainingDue = checkinBooking
    ? checkinBooking.balance_due !== undefined && checkinBooking.balance_due !== null
      ? Math.max(0, toMoneyNumber(checkinBooking.balance_due))
      : Math.max(0, subtractMoney(toMoneyNumber(checkinBooking.total_amount), toMoneyNumber(checkinBooking.total_paid)))
    : 0;
  const ciIsAlreadyPaid = Boolean(checkinBooking) && (checkinBooking.payment_status === 'paid' || !isPositiveMoney(ciRemainingDue));
  const ciOnlinePlatformName =
    (checkinBooking ? getBookingChannelInfo(checkinBooking)?.name : null) || t('checkIn.onlinePlatformFallback');

  return (
    <Box>
      {/* Header */}
      <Box sx={{ mb: { xs: 2, sm: 4 }, display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 1 }}>
        <Box>
          <Typography variant="h4" component="h1" gutterBottom sx={{ fontWeight: 700, color: 'text.primary' }}>
            {t('dashboard:frontDesk.title')}
          </Typography>
          <Typography variant="body1" sx={{
            color: "text.secondary"
          }}>
            {t('dashboard:frontDesk.subtitle')}
          </Typography>
        </Box>
        <IconButton onClick={() => { setNewReservationsRefresh((key) => key + 1); void loadDashboardData(); }} color="primary" size="large" aria-label={t('dashboard:frontDesk.ariaRefresh')}>
          <RefreshIcon />
        </IconButton>
      </Box>
      {/* Summary Stats */}
      {isPhone ? (
        <StatStrip
          sx={{ mb: 2 }}
          items={[
            {
              key: 'available',
              label: t('dashboard:frontDesk.cards.availableRooms'),
              value: availableRooms,
              icon: <AvailableIcon fontSize="small" />,
              color: 'var(--hotel-success)',
              onClick: () => navigate('/room-management?status=available'),
            },
            {
              key: 'occupied',
              label: t('dashboard:frontDesk.cards.occupiedRooms'),
              value: occupiedRooms,
              icon: <OccupiedIcon fontSize="small" />,
              color: 'var(--hotel-warning)',
              onClick: () => navigate('/room-management?status=occupied'),
            },
            {
              key: 'reserved',
              label: t('dashboard:frontDesk.cards.reservedRooms'),
              value: reservedRooms,
              icon: <CalendarIcon fontSize="small" />,
              color: 'var(--hotel-info)',
              onClick: () => navigate('/room-management?status=reserved'),
            },
            {
              key: 'occupancy',
              label: t('dashboard:frontDesk.cards.occupancyRate'),
              value: `${occupancyRate}%`,
              icon: <HotelIcon fontSize="small" />,
              color: 'var(--hotel-primary)',
            },
          ]}
        />
      ) : (
      <Grid container spacing={{ xs: 1.25, sm: 2 }} sx={{ mb: 3 }}>
        <Grid size={{ xs: 6, sm: 6, md: 3 }}>
          <Box
            component={Link}
            to="/room-management?status=available"
            sx={{
              display: 'block',
              textDecoration: 'none',
              color: 'inherit',
              '&:hover .MuiCard-root': { transform: 'translateY(-2px)', boxShadow: 3 },
            }}
          >
            <Card sx={{ bgcolor: 'var(--hotel-success-bg)', border: '1px solid var(--hotel-success-border)', color: 'var(--hotel-success)', boxShadow: 1, transition: 'transform 150ms ease, box-shadow 150ms ease' }}>
              <CardContent sx={{ p: 2, '&:last-child': { pb: 2 } }}>
                <Box
                  sx={{
                    display: "flex",
                    justifyContent: "space-between",
                    alignItems: "center"
                  }}>
                  <Box>
                    <Typography variant="h4" component="div" sx={{ fontWeight: 600 }}>
                      {availableRooms}
                    </Typography>
                    <Typography variant="caption" sx={{ fontSize: '0.75rem', opacity: 0.9 }}>{t('dashboard:frontDesk.cards.availableRooms')}</Typography>
                  </Box>
                  <AvailableIcon sx={{ fontSize: 32, opacity: 0.5 }} />
                </Box>
              </CardContent>
            </Card>
          </Box>
        </Grid>

        <Grid size={{ xs: 6, sm: 6, md: 3 }}>
          <Box
            component={Link}
            to="/room-management?status=occupied"
            sx={{
              display: 'block',
              textDecoration: 'none',
              color: 'inherit',
              '&:hover .MuiCard-root': { transform: 'translateY(-2px)', boxShadow: 3 },
            }}
          >
            <Card sx={{ bgcolor: 'var(--hotel-warning-bg)', border: '1px solid var(--hotel-warning-border)', color: 'var(--hotel-warning)', boxShadow: 1, transition: 'transform 150ms ease, box-shadow 150ms ease' }}>
              <CardContent sx={{ p: 2, '&:last-child': { pb: 2 } }}>
                <Box
                  sx={{
                    display: "flex",
                    justifyContent: "space-between",
                    alignItems: "center"
                  }}>
                  <Box>
                    <Typography variant="h4" component="div" sx={{ fontWeight: 600 }}>
                      {occupiedRooms}
                    </Typography>
                    <Typography variant="caption" sx={{ fontSize: '0.75rem', opacity: 0.9 }}>{t('dashboard:frontDesk.cards.occupiedRooms')}</Typography>
                  </Box>
                  <OccupiedIcon sx={{ fontSize: 32, opacity: 0.5 }} />
                </Box>
              </CardContent>
            </Card>
          </Box>
        </Grid>

        <Grid size={{ xs: 6, sm: 6, md: 3 }}>
          <Box
            component={Link}
            to="/room-management?status=reserved"
            sx={{
              display: 'block',
              textDecoration: 'none',
              color: 'inherit',
              '&:hover .MuiCard-root': { transform: 'translateY(-2px)', boxShadow: 3 },
            }}
          >
            <Card sx={{ bgcolor: 'var(--hotel-info-bg)', border: '1px solid var(--hotel-info-border)', color: 'var(--hotel-info)', boxShadow: 1, transition: 'transform 150ms ease, box-shadow 150ms ease' }}>
              <CardContent sx={{ p: 2, '&:last-child': { pb: 2 } }}>
                <Box
                  sx={{
                    display: "flex",
                    justifyContent: "space-between",
                    alignItems: "center"
                  }}>
                  <Box>
                    <Typography variant="h4" component="div" sx={{ fontWeight: 600 }}>
                      {reservedRooms}
                    </Typography>
                    <Typography variant="caption" sx={{ fontSize: '0.75rem', opacity: 0.9 }}>{t('dashboard:frontDesk.cards.reservedRooms')}</Typography>
                  </Box>
                  <CalendarIcon sx={{ fontSize: 32, opacity: 0.5 }} />
                </Box>
              </CardContent>
            </Card>
          </Box>
        </Grid>

        <Grid size={{ xs: 6, sm: 6, md: 3 }}>
          <Card sx={{ bgcolor: 'var(--hotel-primary-subtle)', border: '1px solid var(--hotel-primary-border)', color: 'var(--hotel-primary-text)', boxShadow: 1 }}>
            <CardContent sx={{ p: 2, '&:last-child': { pb: 2 } }}>
              <Box
                sx={{
                  display: "flex",
                  justifyContent: "space-between",
                  alignItems: "center"
                }}>
                <Box>
                  <Typography variant="h4" component="div" sx={{ fontWeight: 600 }}>
                    {occupancyRate}%
                  </Typography>
                  <Typography variant="caption" sx={{ fontSize: '0.75rem', opacity: 0.9 }}>{t('dashboard:frontDesk.cards.occupancyRate')}</Typography>
                </Box>
                <HotelIcon sx={{ fontSize: 32, opacity: 0.5 }} />
              </Box>
            </CardContent>
          </Card>
        </Grid>
      </Grid>
      )}
      {isPhone && (
        <Box sx={{ mb: 2 }}>
          <ResponsiveTabs
            value={phoneTab}
            onChange={(val) => setPhoneTab(val as 'today' | 'rooms')}
            tabs={[
              {
                value: 'today',
                label: t('common:time.today'),
                badge: todayActivity.check_ins + todayActivity.check_outs,
              },
              {
                value: 'rooms',
                label: t('dashboard:frontDesk.statusOverview'),
                badge: rooms.length,
              },
            ]}
          />
        </Box>
      )}
      {(!isPhone || phoneTab === 'today') && (
        <>
      {/* Today's Activity */}
      <Grid container spacing={2} sx={{ mb: 3 }}>
        <Grid size={{ xs: 12, md: 4 }}>
          <Card sx={{ boxShadow: 1, height: '100%' }}>
            <CardContent sx={{ p: 2, '&:last-child': { pb: 2 } }}>
              <Box
                sx={{
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  gap: 1,
                  mb: 1
                }}>
                <Box sx={{ display: 'flex', alignItems: 'center', minWidth: 0 }}>
                  <CheckInIcon sx={{ mr: 1, color: 'success.main', fontSize: 20 }} />
                  <Typography variant="subtitle2" component="h2" sx={{ fontWeight: 600, fontSize: '0.875rem' }}>
                    {t('dashboard:frontDesk.activity.checkIns')}
                  </Typography>
                </Box>
                {todayActivity.check_ins > 0 && (
                  <Typography
                    variant="caption"
                    component={Link}
                    to="/bookings?view=arriving"
                    sx={{ color: 'primary.main', fontWeight: 700, textDecoration: 'none', flexShrink: 0, '&:hover': { textDecoration: 'underline' } }}
                  >
                    {t('dashboard:frontDesk.viewAll')}
                  </Typography>
                )}
              </Box>
              <Typography variant="h5" component="div" sx={{ fontWeight: 600, color: 'success.main', mb: 1 }}>
                {todayActivity.check_ins}
              </Typography>
              {todayActivity.arrivals.length > 0 ? (
                <Box>
                  {(isPhone ? todayActivity.arrivals.slice(0, 5) : todayActivity.arrivals).map((arrival, index, list) => (
                    <Box
                      key={arrival.booking_id || index}
                      sx={{
                        py: 1,
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'space-between',
                        gap: 1,
                        borderBottom: index < list.length - 1 ? '1px solid var(--hotel-border-subtle)' : 'none',
                      }}
                    >
                      <Box
                        component={Link}
                        to={`/bookings/${arrival.booking_id}`}
                        sx={{
                          flex: 1,
                          minWidth: 0,
                          textDecoration: 'none',
                          color: 'inherit',
                          '&:hover .arrival-room': { color: 'primary.main' },
                        }}
                      >
                        <Typography variant="body2" className="arrival-room" sx={{ fontWeight: 600, transition: 'color 120ms ease' }}>
                          {t('dashboard:frontDesk.roomPrefix', { number: arrival.room_number })}
                        </Typography>
                        <Typography variant="caption" noWrap sx={{ display: 'block', color: "text.secondary" }}>
                          {arrival.guest_name}
                        </Typography>
                      </Box>
                      {['confirmed', 'pending'].includes(arrival.status) && (
                        <Button
                          size="small"
                          variant="outlined"
                          color="success"
                          onClick={() => void handleCheckInFromRoom(arrival.booking_id)}
                          sx={{
                            flexShrink: 0,
                            textTransform: 'none',
                            fontWeight: 700,
                            py: 0.25,
                            px: 1.25,
                            '@media (pointer: coarse)': { minHeight: 44, px: 1.5 },
                          }}
                        >
                          {t('dashboard:frontDesk.quickCheckIn')}
                        </Button>
                      )}
                    </Box>
                  ))}
                  {isPhone && todayActivity.arrivals.length > 5 && (
                    <Typography
                      variant="body2"
                      component={Link}
                      to="/bookings?view=arriving"
                      sx={{ display: 'block', mt: 1, color: 'primary.main', fontWeight: 600 }}
                    >
                      {t('dashboard:frontDesk.activity.viewAllArrivals', { count: todayActivity.arrivals.length })}
                    </Typography>
                  )}
                </Box>
              ) : (
                <Typography variant="body2" sx={{
                  color: "text.secondary"
                }}>
                  {t('dashboard:frontDesk.activity.noCheckIns')}
                </Typography>
              )}
            </CardContent>
          </Card>
        </Grid>

        <Grid size={{ xs: 12, md: 4 }}>
          <Card sx={{ boxShadow: 1, height: '100%' }}>
            <CardContent sx={{ p: 2, '&:last-child': { pb: 2 } }}>
              <Box
                sx={{
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  gap: 1,
                  mb: 1
                }}>
                <Box sx={{ display: 'flex', alignItems: 'center', minWidth: 0 }}>
                  <CheckOutIcon sx={{ mr: 1, color: 'info.main', fontSize: 20 }} />
                  <Typography variant="subtitle2" component="h2" sx={{ fontWeight: 600, fontSize: '0.875rem' }}>
                    {t('dashboard:frontDesk.activity.checkOuts')}
                  </Typography>
                </Box>
                {todayActivity.check_outs > 0 && (
                  <Typography
                    variant="caption"
                    component={Link}
                    to="/bookings?view=departing"
                    sx={{ color: 'primary.main', fontWeight: 700, textDecoration: 'none', flexShrink: 0, '&:hover': { textDecoration: 'underline' } }}
                  >
                    {t('dashboard:frontDesk.viewAll')}
                  </Typography>
                )}
              </Box>
              <Typography variant="h5" component="div" sx={{ fontWeight: 600, color: 'info.main', mb: 1 }}>
                {todayActivity.check_outs}
              </Typography>
              {todayActivity.departures.length > 0 ? (
                <Box>
                  {(isPhone ? todayActivity.departures.slice(0, 5) : todayActivity.departures).map((departure, index, list) => (
                    <Box
                      key={departure.booking_id || index}
                      component={Link}
                      to={`/bookings/${departure.booking_id}`}
                      sx={{
                        display: 'block',
                        py: 1,
                        textDecoration: 'none',
                        color: 'inherit',
                        borderBottom: index < list.length - 1 ? '1px solid var(--hotel-border-subtle)' : 'none',
                        '&:hover .departure-room': { color: 'primary.main' },
                      }}
                    >
                      <Typography variant="body2" className="departure-room" sx={{ fontWeight: 600, transition: 'color 120ms ease' }}>
                        {t('dashboard:frontDesk.roomPrefix', { number: departure.room_number })}
                      </Typography>
                      <Typography variant="caption" noWrap sx={{ display: 'block', color: "text.secondary" }}>
                        {departure.guest_name}
                      </Typography>
                    </Box>
                  ))}
                  {isPhone && todayActivity.departures.length > 5 && (
                    <Typography
                      variant="body2"
                      component={Link}
                      to="/bookings?view=departing"
                      sx={{ display: 'block', mt: 1, color: 'primary.main', fontWeight: 600 }}
                    >
                      {t('dashboard:frontDesk.activity.viewAllDepartures', { count: todayActivity.departures.length })}
                    </Typography>
                  )}
                </Box>
              ) : (
                <Typography variant="body2" sx={{
                  color: "text.secondary"
                }}>
                  {t('dashboard:frontDesk.activity.noCheckOuts')}
                </Typography>
              )}
            </CardContent>
          </Card>
        </Grid>

        <Grid size={{ xs: 12, md: 4 }}>
          <Card sx={{ boxShadow: 1, height: '100%' }}>
            <CardContent sx={{ p: 2, '&:last-child': { pb: 2 } }}>
              <Box
                sx={{
                  display: "flex",
                  alignItems: "center",
                  mb: 1
                }}>
                <WarningIcon sx={{ mr: 1, color: 'error.main', fontSize: 20 }} />
                <Typography variant="subtitle2" component="h2" sx={{ fontWeight: 600, fontSize: '0.875rem' }}>
                  {t('dashboard:frontDesk.activity.attentionRequired')}
                </Typography>
              </Box>
              <Box sx={{ display: 'flex', flexDirection: 'column', gap: 1.5 }}>
                <Box
                  component={Link}
                  to="/room-management?status=maintenance"
                  sx={{
                    display: 'block',
                    textDecoration: 'none',
                    color: 'inherit',
                    borderRadius: 1.5,
                    p: 1,
                    mx: -1,
                    transition: 'background-color 120ms ease',
                    '&:hover': { bgcolor: 'action.hover' },
                  }}
                >
                  <Typography
                    variant="caption"
                    sx={{
                      color: "text.secondary",
                      fontSize: '0.75rem'
                    }}>
                    {t('dashboard:frontDesk.activity.maintenanceRooms')}
                  </Typography>
                  <Typography variant="h6" component="div" sx={{ fontWeight: 600, color: 'warning.main' }}>
                    {maintenanceRooms}
                  </Typography>
                </Box>
              </Box>
            </CardContent>
          </Card>
        </Grid>
      </Grid>
      <NewReservationsStrip refreshKey={newReservationsRefresh} />
      <PinnedHandoversStrip refreshKey={newReservationsRefresh} />
        </>
      )}
      {(!isPhone || phoneTab === 'rooms') && (
      /* Room Status Grid */
      <Card>
        <CardContent>
          <Box
            sx={{
              display: "flex",
              alignItems: { xs: 'stretch', sm: 'center' },
              justifyContent: 'space-between',
              flexDirection: { xs: 'column', sm: 'row' },
              gap: 1.5,
              mb: 2.5
            }}>
            <Box sx={{ display: 'flex', alignItems: 'center', gap: 1.25, flexWrap: 'wrap' }}>
              <Box sx={{ display: 'flex', alignItems: 'center' }}>
                <HotelIcon sx={{ mr: 1, color: 'primary.main', fontSize: 28 }} />
                <Typography variant="h6" component="h2" sx={{ fontWeight: 600 }}>
                  {t('dashboard:frontDesk.statusOverview')}
                </Typography>
              </Box>
              {filteredOverviewRooms.length !== rooms.length && (
                <Typography variant="caption" sx={{ color: 'text.secondary', fontWeight: 600 }}>
                  {t('dashboard:frontDesk.showingFilteredRooms', { shown: filteredOverviewRooms.length, total: rooms.length })}
                </Typography>
              )}
            </Box>
            <TextField
              size="small"
              value={gridSearch}
              onChange={(e) => setGridSearch(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Escape' && gridSearch) {
                  e.preventDefault();
                  setGridSearch('');
                }
              }}
              placeholder={t('dashboard:frontDesk.filterRoomsPlaceholder')}
              slotProps={{
                input: {
                  startAdornment: (
                    <InputAdornment position="start">
                      <SearchIcon sx={{ fontSize: 16, color: 'text.secondary' }} />
                    </InputAdornment>
                  ),
                  endAdornment: gridSearch ? (
                    <InputAdornment position="end">
                      <IconButton
                        size="small"
                        aria-label={t('dashboard:frontDesk.clearRoomFilterAria')}
                        onClick={() => setGridSearch('')}
                        sx={{ p: 0.25 }}
                      >
                        <CloseIcon sx={{ fontSize: 14 }} />
                      </IconButton>
                    </InputAdornment>
                  ) : undefined,
                },
                htmlInput: { 'aria-label': t('dashboard:frontDesk.filterRoomsPlaceholder') },
              }}
              sx={{ width: { xs: '100%', sm: 230 } }}
            />
          </Box>

          {/* Interactive Legend */}
          <Box
            sx={{
              mb: { xs: 2, sm: 3 },
              display: 'flex',
              flexWrap: { xs: 'nowrap', sm: 'wrap' },
              overflowX: { xs: 'auto', sm: 'visible' },
              scrollbarWidth: 'none',
              '&::-webkit-scrollbar': { display: 'none' },
              pb: { xs: 0.5, sm: 0 },
              '& > *': { flexShrink: 0 },
              gap: { xs: 1, sm: 1.5 },
            }}
          >
            {([
              {
                key: 'available' as const,
                icon: <AvailableIcon />,
                label: statusLabel(t, 'room', 'available'),
                fg: 'var(--hotel-success)',
                bg: 'var(--hotel-success-bg)',
                border: 'var(--hotel-success-border)',
              },
              {
                key: 'occupied' as const,
                icon: <OccupiedIcon />,
                label: statusLabel(t, 'room', 'occupied'),
                fg: 'var(--hotel-warning)',
                bg: 'var(--hotel-warning-bg)',
                border: 'var(--hotel-warning-border)',
              },
              {
                key: 'reserved' as const,
                icon: <CalendarIcon />,
                label: statusLabel(t, 'room', 'reserved'),
                fg: 'var(--hotel-info)',
                bg: 'var(--hotel-info-bg)',
                border: 'var(--hotel-info-border)',
              },
              {
                key: 'cleaning' as const,
                icon: <CleaningIcon />,
                label: t('dashboard:frontDesk.legend.cleaningAuto'),
                fg: 'var(--hotel-info)',
                bg: 'var(--hotel-info-bg)',
                border: 'var(--hotel-info-border)',
              },
              {
                key: 'maintenance' as const,
                icon: <MaintenanceIcon />,
                label: statusLabel(t, 'room', 'maintenance'),
                fg: 'var(--hotel-neutral)',
                bg: 'var(--hotel-neutral-bg)',
                border: 'var(--hotel-neutral-border)',
              },
            ]).map((item) => {
              const selected = gridStatusFilter === item.key;
              return (
                <Chip
                  key={item.key}
                  icon={item.icon}
                  label={item.label}
                  size="small"
                  aria-pressed={selected}
                  onClick={() => setGridStatusFilter((cur) => (cur === item.key ? 'all' : item.key))}
                  sx={{
                    bgcolor: item.bg,
                    color: item.fg,
                    border: selected ? `2px solid ${item.fg}` : `1px solid ${item.border}`,
                    fontWeight: selected ? 800 : 600,
                    cursor: 'pointer',
                    opacity: gridStatusFilter !== 'all' && !selected ? 0.65 : 1,
                    transition: 'opacity 120ms ease, border-color 120ms ease',
                    '&:hover, &:focus, &.Mui-focusVisible': {
                      bgcolor: item.bg,
                    },
                  }}
                />
              );
            })}
          </Box>

          {/* Rooms: status-grouped sections on phone, tile grid on desktop */}
          {isPhone ? (
            <Box>
              {PHONE_ROOM_SECTIONS.map(({ status, needsAttention }) => {
                const sectionRooms = filteredOverviewRooms.filter((room) => room.status === status);
                if (sectionRooms.length === 0) return null;
                return (
                  <CollapsibleSection
                    key={status}
                    title={getStatusLabel(status)}
                    badge={<Chip size="small" label={sectionRooms.length} />}
                    collapseOnPhone={!needsAttention}
                    sx={{ mb: 1 }}
                  >
                    {sectionRooms.map((room) => {
                      const holdRange =
                        (room.status === 'reserved' || room.status === 'reserved_dirty') && room.check_in_date && room.check_out_date
                          ? formatHoldRange(room.check_in_date, room.check_out_date)
                          : null;
                      const metaParts = [
                        room.current_guest ? room.room_type : null,
                        holdRange,
                      ].filter(Boolean);
                      return (
                        <MobileCardRow
                          key={room.id}
                          title={t('dashboard:frontDesk.roomPrefix', { number: room.room_number })}
                          subtitle={room.current_guest || room.room_type}
                          meta={metaParts.length > 0 ? metaParts.join(' · ') : undefined}
                          wrapMeta
                          status={<StatusChip status={room.status} label={getStatusLabel(room.status)} />}
                          onClick={() => handleRoomClick(room)}
                        />
                      );
                    })}
                  </CollapsibleSection>
                );
              })}
            </Box>
          ) : (
          <Grid container spacing={{ xs: 1, sm: 2 }}>
            {filteredOverviewRooms.map((room) => (
              <Grid key={room.id} size={{ xs: 4, sm: 4, md: 3, lg: 2 }}>
                <Tooltip
                  title={
                    <Box>
                      <Typography variant="subtitle2" component="div" sx={{ fontWeight: 600 }}>
                        {t('dashboard:frontDesk.roomPrefix', { number: room.room_number })}
                      </Typography>
                      <Typography variant="caption">{t('dashboard:frontDesk.tooltip.type')} {room.room_type}</Typography>
                      {room.current_guest && (
                        <>
                          <Divider sx={{ my: 0.5, bgcolor: 'var(--hotel-border)' }} />
                          <Typography variant="caption">{t('dashboard:frontDesk.tooltip.guest')} {room.current_guest}</Typography>
                        </>
                      )}
                      {/* Show status notes if available */}
                      {room.status_notes && (
                        <>
                          <Divider sx={{ my: 0.5, bgcolor: 'var(--hotel-border)' }} />
                          <Typography variant="caption" sx={{ fontWeight: 600, display: 'block', mt: 0.5 }}>
                            {t('dashboard:frontDesk.tooltip.notes')}
                          </Typography>
                          <Typography
                            variant="caption"
                            sx={{
                              display: "block",
                              fontStyle: 'italic',
                              whiteSpace: 'pre-wrap'
                            }}>
                            {room.status_notes}
                          </Typography>
                        </>
                      )}
                      {/* Show "Click for details" if no notes */}
                      {!room.status_notes && (
                        <>
                          <Divider sx={{ my: 0.5, bgcolor: 'var(--hotel-border)' }} />
                          <Typography variant="caption" sx={{ fontStyle: 'italic', opacity: 0.8 }}>
                            {t('dashboard:frontDesk.tooltip.clickDetails')}
                          </Typography>
                        </>
                      )}
                    </Box>
                  }
                  arrow
                  placement="top"
                >
                  <Paper
                    elevation={3}
                    onClick={() => handleRoomClick(room)}
                    sx={{
                      p: { xs: 1, sm: 2 },
                      textAlign: 'center',
                      bgcolor: `color-mix(in srgb, ${getRoomStatusColor(room)} 12%, transparent)`,
                      color: getRoomStatusColor(room),
                      border: `1px solid color-mix(in srgb, ${getRoomStatusColor(room)} 32%, transparent)`,
                      cursor: 'pointer',
                      transition: 'all 0.5s cubic-bezier(0.4, 0, 0.2, 1)',
                      animation: 'fadeIn 0.4s ease-in-out',
                      minHeight: { xs: 116, sm: 180 },
                      display: 'flex',
                      flexDirection: 'column',
                      justifyContent: 'space-between',
                      '@keyframes fadeIn': {
                        from: {
                          opacity: 0,
                          transform: 'scale(0.95)',
                        },
                        to: {
                          opacity: 1,
                          transform: 'scale(1)',
                        },
                      },
                      '&:hover': {
                        boxShadow: 4,
                      },
                      position: 'relative',
                    }}
                  >
                    <Box
                      sx={{
                        mb: 1,
                        transition: 'transform 0.3s ease',
                        '&:hover': {
                          transform: 'scale(1.1) rotate(5deg)',
                        },
                      }}
                    >
                      {getRoomStatusIcon(room.status)}
                    </Box>
                    <Typography
                      variant="h6"
                      component="div"
                      sx={{
                        fontWeight: 700,
                        mb: 0.5,
                        transition: 'all 0.3s ease',
                      }}
                    >
                      {room.room_number}
                    </Typography>
                    <Typography
                      variant="caption"
                      sx={{
                        display: 'block',
                        opacity: 0.9,
                        fontSize: '0.7rem',
                        transition: 'opacity 0.3s ease',
                      }}
                    >
                      {room.room_type}
                    </Typography>
                    <Typography
                      variant="caption"
                      sx={{
                        display: 'block',
                        fontWeight: 600,
                        mt: 0.5,
                        fontSize: '0.65rem',
                        transition: 'all 0.3s ease',
                        
                      }}
                    >
                      {getStatusLabel(room.status)}
                    </Typography>
                    {(room.status === 'reserved' || room.status === 'reserved_dirty') && room.check_in_date && room.check_out_date && (
                      <Typography
                        variant="caption"
                        title={formatHoldRange(room.check_in_date, room.check_out_date)}
                        sx={{
                          display: 'block',
                          fontWeight: 700,
                          fontSize: '0.62rem',
                          whiteSpace: 'nowrap',
                          overflow: 'hidden',
                          textOverflow: 'ellipsis',
                        }}
                      >
                        {formatHoldRange(room.check_in_date, room.check_out_date)}
                      </Typography>
                    )}

                    {/* Check-out date indicator */}
                    {room.check_out_date && room.status === 'occupied' && (
                      <Box sx={{ mt: 1, pt: 1, borderTop: '1px solid color-mix(in srgb, currentColor 28%, transparent)' }}>
                        <Typography variant="caption" sx={{ fontSize: '0.6rem', display: 'block' }}>
                          {t('dashboard:frontDesk.tile.out')} {fmtShortDate(room.check_out_date)}
                        </Typography>
                      </Box>
                    )}

                    {/* Next check-in indicator */}
                    {!room.current_guest && room.next_check_in && (
                      <Box sx={{ mt: 1, pt: 1, borderTop: '1px solid color-mix(in srgb, currentColor 28%, transparent)' }}>
                        <Typography variant="caption" sx={{ fontSize: '0.6rem', display: 'block' }}>
                          {t('dashboard:frontDesk.tile.next')} {fmtShortDate(room.next_check_in)}
                        </Typography>
                      </Box>
                    )}

                    {/* Maintenance schedule indicator */}
                    {room.status === 'maintenance' && (room.maintenance_start_date || room.maintenance_end_date) && (
                      <Box sx={{ mt: 1, pt: 1, borderTop: '1px solid color-mix(in srgb, currentColor 28%, transparent)' }}>
                        {room.maintenance_start_date && (
                          <Typography variant="caption" sx={{ fontSize: '0.6rem', display: 'block' }}>
                            {t('dashboard:frontDesk.tile.start')} {fmtDateTime(room.maintenance_start_date)}
                          </Typography>
                        )}
                        {room.maintenance_end_date && (
                          <Typography variant="caption" sx={{ fontSize: '0.6rem', display: 'block' }}>
                            {t('dashboard:frontDesk.tile.end')} {fmtDateTime(room.maintenance_end_date)}
                          </Typography>
                        )}
                      </Box>
                    )}

                    {/* Cleaning schedule indicator */}
                    {room.status === 'cleaning' && (room.cleaning_start_date || room.cleaning_end_date) && (
                      <Box sx={{ mt: 1, pt: 1, borderTop: '1px solid color-mix(in srgb, currentColor 28%, transparent)' }}>
                        {room.cleaning_start_date && (
                          <Typography variant="caption" sx={{ fontSize: '0.6rem', display: 'block' }}>
                            {t('dashboard:frontDesk.tile.start')} {fmtDateTime(room.cleaning_start_date)}
                          </Typography>
                        )}
                        {room.cleaning_end_date && (
                          <Typography variant="caption" sx={{ fontSize: '0.6rem', display: 'block' }}>
                            {t('dashboard:frontDesk.tile.end')} {fmtDateTime(room.cleaning_end_date)}
                          </Typography>
                        )}
                      </Box>
                    )}

                    {/* Reserved period indicator */}
                    {room.status === 'reserved' && !room.check_in_date && (room.reserved_start_date || room.reserved_end_date) && (
                      <Box sx={{ mt: 1, pt: 1, borderTop: '1px solid color-mix(in srgb, currentColor 28%, transparent)' }}>
                        {room.reserved_start_date && (
                          <Typography variant="caption" sx={{ fontSize: '0.6rem', display: 'block' }}>
                            {t('dashboard:frontDesk.tile.start')} {fmtDateTime(room.reserved_start_date)}
                          </Typography>
                        )}
                        {room.reserved_end_date && (
                          <Typography variant="caption" sx={{ fontSize: '0.6rem', display: 'block' }}>
                            {t('dashboard:frontDesk.tile.end')} {fmtDateTime(room.reserved_end_date)}
                          </Typography>
                        )}
                      </Box>
                    )}
                  </Paper>
                </Tooltip>
              </Grid>
            ))}
          </Grid>
          )}
        </CardContent>
      </Card>
      )}
      {/* Room Status Change Dialog */}
      {statusDialogOpen && (
        <RoomEventDialog
          open={statusDialogOpen}
          onClose={() => setStatusDialogOpen(false)}
          roomId={selectedRoom ? String(selectedRoom.id) : null}
          roomNumber={selectedRoom?.room_number}
          currentStatus={selectedRoom?.status}
          onSuccess={() => {
            setStatusDialogOpen(false);
            // Reload dashboard data after successful status change
            setNewReservationsRefresh((key) => key + 1);
            loadDashboardData();
          }}
        />
      )}
      {/* Check-In Dialog */}
      <Dialog open={checkinModalOpen} onClose={() => { if (!processingCheckIn) { setCheckinModalOpen(false); setCheckinBooking(null); setCheckInError(null); } }} maxWidth="sm" fullWidth>
        <DialogTitle sx={{ bgcolor: 'var(--hotel-success-bg)', color: 'var(--hotel-success)', py: 2, px: { xs: 2, sm: 3 } }}>
          <Box sx={{ display: 'flex', alignItems: 'center', gap: 1.5 }}>
            <LoginIcon sx={{ fontSize: 28 }} />
            <Typography variant="h6" component="span" sx={{ fontWeight: 600 }}>
              {t('checkIn.title', { room: checkinBooking?.room_number || checkinBooking?.room_id })}
            </Typography>
          </Box>
        </DialogTitle>
        <DialogContent sx={{ pt: 3, px: { xs: 2, sm: 3 } }}>
          {checkInError && (
            <Alert severity="error" sx={{ mb: 2 }}>
              {checkInError}
            </Alert>
          )}
          {checkinBooking && (
            <Box>
              <Paper elevation={0} sx={{ p: 2, mb: 2, bgcolor: 'var(--hotel-surface-sunken)', borderRadius: 2 }}>
                <Typography variant="subtitle2" component="div" gutterBottom sx={{
                  color: "text.secondary"
                }}>
                  {t('checkIn.bookingNumber', { number: checkinBooking.booking_number || checkinBooking.folio_number })}
                </Typography>
                <Grid container spacing={2} sx={{ mt: 1 }}>
                  <Grid size={12}>
                    <Typography variant="h6" component="div" sx={{
                      fontWeight: 600
                    }}>{checkinBooking.guest_name || t('dashboard:frontDesk.guestFallback')}</Typography>
                  </Grid>
                  <Grid size={{ xs: 12, sm: 6 }}>
                    <Typography variant="caption" sx={{
                      color: "text.secondary"
                    }}>{t('checkIn.summary.checkIn')}</Typography>
                    <Typography variant="body2" sx={{
                      fontWeight: 500
                    }}>
                      {fmtDayName(checkinBooking.check_in_date)}
                    </Typography>
                  </Grid>
                  <Grid size={{ xs: 12, sm: 6 }}>
                    <Typography variant="caption" sx={{
                      color: "text.secondary"
                    }}>{t('checkIn.summary.checkOut')}</Typography>
                    <Typography variant="body2" sx={{
                      fontWeight: 500
                    }}>
                      {fmtDayName(checkinBooking.check_out_date)}
                    </Typography>
                  </Grid>
                  <Grid size={{ xs: 12, sm: 6 }}>
                    <Typography variant="caption" sx={{
                      color: "text.secondary"
                    }}>{t('checkIn.summary.roomType')}</Typography>
                    <Typography variant="body2" sx={{
                      fontWeight: 500
                    }}>{checkinBooking.room_type || t('dashboard:frontDesk.notAvailable')}</Typography>
                  </Grid>
                  <Grid size={{ xs: 12, sm: 6 }}>
                    <Typography variant="caption" sx={{
                      color: "text.secondary"
                    }}>{t('checkIn.summary.totalAmount')}</Typography>
                    <Typography variant="body2" sx={{
                      fontWeight: 500
                    }}>{formatCurrency(Number(checkinBooking.total_amount || 0))}</Typography>
                  </Grid>
                </Grid>
              </Paper>

              <Typography variant="subtitle2" component="h3" color="primary" sx={{ mb: 1 }}>{t('checkIn.guestInformation')}</Typography>
              <Grid container spacing={1.5} sx={{ mb: 2 }}>
                <Grid size={{ xs: 12, sm: 6 }}>
                  <TextField fullWidth size="small" required label={t('checkIn.icPassport')} value={ciIcNumber}
                    onChange={(e) => setCiIcNumber(e.target.value)}
                    error={!ciIcNumber.trim()}
                    helperText={!ciIcNumber.trim() ? t('checkIn.icRequired') : ' '} />
                </Grid>
                <Grid size={{ xs: 12, sm: 6 }}>
                  <TextField fullWidth size="small" type="tel" label={t('checkIn.phone')} value={ciPhone}
                    onChange={(e) => setCiPhone(e.target.value)} helperText={t('checkIn.phoneOptional')} />
                </Grid>
              </Grid>

              <Typography variant="subtitle2" component="h3" color="primary" sx={{ mb: 1 }}>{t('checkIn.paymentSection')}</Typography>
              {ciIsAlreadyPaid ? (
                <Alert severity="success" sx={{ mb: 1.5, py: 0 }}>
                  {t('payment.paid')} ({formatCurrency(toMoneyNumber(checkinBooking.total_paid ?? checkinBooking.total_amount))})
                </Alert>
              ) : (
                <>
                  {ciIsOnlineReservation && (
                    <Alert severity="success" sx={{ mb: 1.5, py: 0 }}>
                      {t('checkIn.settledOnlineNotice', {
                        platform: ciOnlinePlatformName,
                        amount: formatCurrency(Number(checkinBooking.total_amount || 0)),
                      })}
                    </Alert>
                  )}
                  <ToggleButtonGroup value={ciPaymentChoice} exclusive onChange={(_, val) => { if (val) setCiPaymentChoice(val); }} fullWidth size="small" orientation={isPhone ? 'vertical' : 'horizontal'} sx={{ mb: 1.5 }}>
                    <ToggleButton value="pay_now" color="success" sx={{ py: 1, fontWeight: 600 }}>
                      <PaymentIcon sx={{ mr: 0.5, fontSize: 18 }} /> {t('checkIn.makePaymentNow')}
                    </ToggleButton>
                    <ToggleButton value="pay_later" color="warning" sx={{ py: 1, fontWeight: 600 }}>
                      <MoneyOffIcon sx={{ mr: 0.5, fontSize: 18 }} /> {ciIsOnlineReservation ? t('checkIn.settledOnline') : t('checkIn.payLater')}
                    </ToggleButton>
                  </ToggleButtonGroup>
                  {ciPaymentChoice === 'pay_now' && (
                    <Grid container spacing={1.5} sx={{ mb: 1.5 }}>
                      <Grid size={{ xs: 12, sm: 6 }}>
                        <FormControl fullWidth size="small">
                          <InputLabel>{t('checkIn.paymentMethod')}</InputLabel>
                          <Select value={ciPaymentMethod} onChange={(e) => setCiPaymentMethod(e.target.value as string)} label={t('checkIn.paymentMethod')}>
                            {PAYMENT_METHODS.map((m: string) => <MenuItem key={m} value={m}>{m}</MenuItem>)}
                          </Select>
                        </FormControl>
                      </Grid>
                      <Grid size={{ xs: 12, sm: 6 }}>
                        <TextField fullWidth size="small" label={t('checkIn.amountPaid')} type="number" value={ciAmountPaid} onChange={(e) => setCiAmountPaid(parseFloat(e.target.value) || 0)}
                          slotProps={{
                            input: { startAdornment: <InputAdornment position="start">{currencySymbol}</InputAdornment>, inputProps: { min: 0, step: 0.01 } }
                          }} />
                      </Grid>
                    </Grid>
                  )}
                  {ciPaymentChoice === 'pay_later' && !ciIsOnlineReservation && (
                    <Alert severity="info" sx={{ mb: 1.5, py: 0 }}>{t('checkIn.payLaterNotice')}</Alert>
                  )}
                </>
              )}

              <Typography variant="subtitle2" component="h3" color="primary" sx={{ mb: 1 }}>{t('checkIn.depositSection')}</Typography>
              <ToggleButtonGroup value={ciDepositChoice} exclusive onChange={(_, val) => { if (val) setCiDepositChoice(val); }} fullWidth size="small" orientation={isPhone ? 'vertical' : 'horizontal'} sx={{ mb: 1.5 }}>
                <ToggleButton value="receive" color="success" sx={{ py: 1, fontWeight: 600 }}>
                  <PaymentIcon sx={{ mr: 0.5, fontSize: 18 }} /> {t('checkIn.receiveDeposit')}
                </ToggleButton>
                <ToggleButton value="waive" color="error" sx={{ py: 1, fontWeight: 600 }}>
                  <MoneyOffIcon sx={{ mr: 0.5, fontSize: 18 }} /> {t('checkIn.waiveDeposit')}
                </ToggleButton>
              </ToggleButtonGroup>
              {ciDepositChoice === 'receive' && (
                <Grid container spacing={1.5} sx={{ mb: 1.5 }}>
                  <Grid size={{ xs: 12, sm: 6 }}>
                    <FormControl fullWidth size="small">
                      <InputLabel>{t('checkIn.depositMethod')}</InputLabel>
                      <Select value={ciDepositMethod} onChange={(e) => setCiDepositMethod(e.target.value as string)} label={t('checkIn.depositMethod')}>
                        {PAYMENT_METHODS.map((m: string) => <MenuItem key={m} value={m}>{m}</MenuItem>)}
                      </Select>
                    </FormControl>
                  </Grid>
                  <Grid size={{ xs: 12, sm: 6 }}>
                    <TextField fullWidth size="small" label={t('checkIn.depositAmount')} type="number" value={ciDepositAmount} onChange={(e) => setCiDepositAmount(parseFloat(e.target.value) || 0)}
                      slotProps={{
                        input: { startAdornment: <InputAdornment position="start">{currencySymbol}</InputAdornment>, inputProps: { min: 0, step: 0.01 } }
                      }} />
                  </Grid>
                </Grid>
              )}
              {ciDepositChoice === 'waive' && (
                <TextField fullWidth size="small" label={t('checkIn.waiveReasonLabel')} value={ciWaiveReason} onChange={(e) => setCiWaiveReason(e.target.value)}
                  multiline rows={2} placeholder={t('checkIn.waiveReasonPlaceholder')} helperText={t('checkIn.waiveReasonHelper')} sx={{ mb: 1.5 }} />
              )}
            </Box>
          )}
        </DialogContent>
        <DialogActions sx={{ px: { xs: 2, sm: 3 }, pt: 2, pb: { xs: 'calc(14px + var(--sab, 0px))', sm: 2 }, bgcolor: 'var(--hotel-surface-sunken)', borderTop: 1, borderColor: 'divider' }}>
          <Button onClick={() => { setCheckinModalOpen(false); setCheckinBooking(null); setCheckInError(null); }} disabled={processingCheckIn}>{t('common:actions.cancel')}</Button>
          <Button variant="contained" color="success" onClick={handleConfirmCheckIn} disabled={processingCheckIn || !ciIcNumber.trim()}
            startIcon={processingCheckIn ? <CircularProgress size={20} color="inherit" /> : <LoginIcon />}>
            {processingCheckIn ? t('checkIn.processing') : t('checkIn.checkInNow')}
          </Button>
        </DialogActions>
      </Dialog>
    </Box>
  );
};

export default ReceptionistDashboard;
