// Self-hosted Caveat, in the weights this timeline uses. It replaced a
// <link> to Google Fonts appended at mount, which the production CSP blocked
// (style-src permits no cross-origin stylesheet), so the handwritten labels
// have been rendering in the fallback font.
import '@fontsource/caveat/latin-400.css';
import '@fontsource/caveat/latin-600.css';
import '@fontsource/caveat/latin-700.css';
import '@fontsource/caveat/latin-ext-400.css';
import '@fontsource/caveat/latin-ext-600.css';
import '@fontsource/caveat/latin-ext-700.css';
import React, { useState, useEffect, useRef, useCallback, useMemo } from 'react';
import {
  Box,
  Button,
  Paper,
  Typography,
  Chip,
  Alert,
  FormControl,
  Select,
  MenuItem,
  IconButton,
  Popover,
  Divider,
  Tooltip,
} from '@mui/material';
import {
  ChevronLeft,
  ChevronRight,
  Refresh,
  Person,
  Phone,
  Email,
  CalendarToday,
  Payment,
  CardGiftcard,
  Notes,
  AttachMoney,
  Block as BlockIcon,
  LockOpen as UnblockIcon,
} from '@mui/icons-material';
import { LogoLoader } from '../../../components';
import { BottomSheet } from '../../../components/common/BottomSheet';
import { Link } from '../../../router';
import { Room, BookingWithDetails } from '../../../types';
import type { RoomBlockWithDetails } from '../../../types/room.types';
import {
  getLocalizedStatusLabel,
  getUnifiedStatusColor,
} from '../config';
import { useAuth } from '../../../auth/AuthContext';
import { useCurrency } from '../../../hooks/useCurrency';
import { useIsPhone } from '../../../hooks/useIsPhone';
import { useBookingsWithDetails } from '../../bookings/hooks/useBookingQueries';
import { useReleaseRoomBlock, useRoomBlocks, useRooms } from '../hooks/useRoomQueries';
import { addLocalDays, formatLocalDate, parseLocalDate, toHotelDateString } from '../../../utils/date';
import { formatHoldRange, selectSoonestHoldingBooking } from '../utils/roomManagementUtils';
import { useTranslation } from '../../../i18n/useTranslation';
import { dateFormatter } from '../../../i18n/format';
import { statusLabel } from '../../../i18n/statusLabel';
import { isPositiveMoney, toMoneyNumber } from '../../../utils/money';
import { errorMessage } from '../../../utils/errorMessage';
import { CreatedByStaffIcon } from './CreatedByStaffIcon';
import { preloadErpWasm } from '../../../wasm/erpWasmRuntime';
import { useErpWasmReady } from '../../../hooks/useErpWasmReady';
import { layoutReservationTimeline } from '../utils/timelineLayout';

// ── Layout ────────────────────────────────────────────────────────────────
const ROOM_COL = 220;
const DAY_W = 88;
const ROW_H = 76;
const LANE_H = 58;
const ROW_PAD_Y = 8;
const HATCHED_LEGEND_BG =
  'repeating-linear-gradient(135deg, color-mix(in srgb, var(--hotel-error) 22%, transparent) 0 6px, transparent 6px 12px)';

// ── Concept B "sketchy" palette ───────────────────────────────────────────
const PALETTE = {
  pageBg: 'var(--hotel-bg)',
  panelBg: 'var(--hotel-surface)',
  headerBg: 'var(--hotel-hover)',
  ink: 'var(--hotel-text)',
  inkMuted: 'var(--hotel-text-secondary)',
  inkSubtle: 'var(--hotel-text-secondary)',
  todayAccent: 'var(--hotel-primary)',
  rowDivider: 'var(--hotel-border)',
  zebra: 'var(--hotel-active)',
  inkWash: 'color-mix(in srgb, var(--hotel-text) 8%, transparent)',
  inkHover: 'color-mix(in srgb, var(--hotel-text) 5%, transparent)',
};

// Status bar fill + border — tinted status tokens (see theme/tokens.ts).
function statusBarColors(status: string, isComplimentary?: boolean): { bg: string; border: string } {
  if (isComplimentary) return { bg: 'var(--hotel-success-bg)', border: 'var(--hotel-success)' };
  switch (status) {
    case 'checked_in':
    case 'auto_checked_in':
    case 'occupied':
      return { bg: 'var(--hotel-warning-bg)', border: 'var(--hotel-warning)' };
    case 'reserved':
    case 'confirmed':
      return { bg: 'var(--hotel-info-bg)', border: 'var(--hotel-info)' };
    case 'pending':
      return { bg: 'color-mix(in srgb, var(--hotel-chart-4) 16%, transparent)', border: 'var(--hotel-chart-4)' };
    default:
      return { bg: 'var(--hotel-neutral-bg)', border: 'var(--hotel-neutral)' };
  }
}

function sameDay(a: Date, b: Date): boolean {
  return (
    a.getFullYear() === b.getFullYear() &&
    a.getMonth() === b.getMonth() &&
    a.getDate() === b.getDate()
  );
}

interface TimelineBooking {
  id: number | string;
  booking_number?: string;
  room_id: number | string;
  room_number?: string;
  room_type?: string;
  guest_name: string;
  guest_email?: string;
  guest_phone?: string;
  check_in_date: string;
  check_out_date: string;
  status: string;
  payment_status?: string;
  payment_method?: string;
  total_amount?: number | string;
  price_per_night?: number | string;
  number_of_nights?: number;
  deposit_amount?: number | string;
  deposit_paid?: boolean;
  special_requests?: string;
  is_complimentary?: boolean;
  complimentary_nights?: number;
  complimentary_start_date?: string;
  complimentary_end_date?: string;
  complimentary_reason?: string;
  number_of_guests?: number;
  extra_bed_count?: number;
  extra_bed_charge?: number | string;
  company_name?: string;
  rate_code?: string;
  created_by_name?: string | null;
}

type TimelineBookingBar = TimelineBooking & {
  startCol: number;
  endCol: number;
  lane: number;
};

const EMPTY_TIMELINE_BOOKINGS: TimelineBooking[] = [];
const EMPTY_ROOM_LAYOUT: { bars: TimelineBookingBar[]; laneCount: number } = {
  bars: [],
  laneCount: 1,
};

interface TimelineRoomBlockBar {
  block: RoomBlockWithDetails;
  startCol: number;
  endCol: number;
}

const EMPTY_TIMELINE_BLOCK_BARS: TimelineRoomBlockBar[] = [];

const DAY_MS = 24 * 60 * 60 * 1000;

function calendarDayOffset(baseDate: Date, targetIso: string): number {
  const parsed = parseLocalDate(targetIso.split('T')[0]);
  const baseUtc = Date.UTC(baseDate.getFullYear(), baseDate.getMonth(), baseDate.getDate());
  const targetUtc = Date.UTC(parsed.getFullYear(), parsed.getMonth(), parsed.getDate());
  return Math.round((targetUtc - baseUtc) / DAY_MS);
}

const gridRoomKey = (id: string | number): string | null => {
  const n = Number(id);
  return Number.isFinite(n) ? String(n) : null;
};

function blockTypeShortCode(blockType: string): string {
  switch (blockType) {
    case 'out_of_order':
      return 'OOO';
    case 'out_of_service':
      return 'OOS';
    default:
      return blockType.toUpperCase();
  }
}

interface TimelineRoomRowProps {
  room: Room;
  roomCol: number;
  dayW: number;
  isPhone: boolean;
  roomBookings: TimelineBooking[];
  roomBookingBars: TimelineBookingBar[];
  roomBlockBars: TimelineRoomBlockBar[];
  laneCount: number;
  holdRange: string | undefined;
  reservedHoldLabel: string | undefined;
  perNightText: string;
  todayColIndex: number;
  gridBg: string;
  onBarMouseEnter: (e: React.MouseEvent<HTMLElement>, booking: TimelineBooking) => void;
  onBarMouseLeave: () => void;
  onBarClick: (e: React.MouseEvent<HTMLElement>, booking: TimelineBooking) => void;
  onBlockClick: (e: React.MouseEvent<HTMLElement>, block: RoomBlockWithDetails) => void;
}

const TimelineRoomRow: React.FC<TimelineRoomRowProps> = React.memo(({
  room,
  roomCol,
  dayW,
  isPhone,
  roomBookings,
  roomBookingBars,
  roomBlockBars,
  laneCount,
  holdRange,
  reservedHoldLabel,
  perNightText,
  todayColIndex,
  gridBg,
  onBarMouseEnter,
  onBarMouseLeave,
  onBarClick,
  onBlockClick,
}) => {
  const { t } = useTranslation('rooms');
  const { format: formatCurrency } = useCurrency();
  const rowHeight = Math.max(ROW_H, ROW_PAD_Y * 2 + laneCount * LANE_H);
  const showHoldRange = Boolean(holdRange) && !roomBookings.some((b) => ['checked_in', 'auto_checked_in', 'occupied'].includes(b.status));

  return (
    <Box
      sx={{
        display: 'flex',
        borderBottom: `1px solid ${PALETTE.rowDivider}`,
        position: 'relative',
        height: rowHeight,
      }}
    >
      {/* Room info cell (sticky) */}
      <Box
        sx={{
          width: roomCol,
          flexShrink: 0,
          borderRight: `2px solid ${PALETTE.ink}`,
          px: isPhone ? 1 : 1.75,
          py: 1.25,
          bgcolor: PALETTE.panelBg,
          display: 'flex',
          flexDirection: 'column',
          justifyContent: 'center',
          position: 'sticky',
          left: 0,
          zIndex: 5,
        }}
      >
        <Typography sx={{ fontFamily: 'inherit', fontWeight: 700, fontSize: isPhone ? 18 : 22, color: PALETTE.ink, lineHeight: 1.1 }}>
          {room.room_number}
        </Typography>
        <Typography sx={{ fontFamily: 'inherit', fontSize: isPhone ? 12 : 14, color: PALETTE.inkSubtle, lineHeight: 1.1, whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>
          {room.room_type}
        </Typography>
        <Typography sx={{ fontFamily: 'inherit', fontSize: isPhone ? 12 : 14, color: PALETTE.todayAccent, fontWeight: 600, lineHeight: 1.1 }}>
          {formatCurrency(toMoneyNumber(room.price_per_night))}{perNightText}
        </Typography>
        {showHoldRange && reservedHoldLabel && (
          <Typography
            title={reservedHoldLabel}
            sx={{
              fontFamily: 'inherit',
              fontSize: isPhone ? 11 : 13,
              color: PALETTE.ink,
              fontWeight: 700,
              lineHeight: 1.15,
              whiteSpace: 'nowrap',
              overflow: 'hidden',
              textOverflow: 'ellipsis',
            }}
          >
            {reservedHoldLabel}
          </Typography>
        )}
      </Box>

      {/* Day cell backgrounds (single repeating CSS gradient layer) */}
      <Box
        sx={{
          position: 'absolute',
          left: roomCol,
          top: 0,
          right: 0,
          bottom: 0,
          pointerEvents: 'none',
          backgroundImage: gridBg,
        }}
      />
      {todayColIndex >= 0 && (
        <Box
          sx={{
            position: 'absolute',
            left: roomCol + todayColIndex * dayW,
            width: dayW,
            top: 0,
            bottom: 0,
            pointerEvents: 'none',
            bgcolor: 'color-mix(in srgb, var(--hotel-primary) 5%, transparent)',
          }}
        />
      )}

      {/* Room block overlay bars (OOO/OOS) */}
      {roomBlockBars.map(({ block, startCol, endCol }) => {
        const span = endCol - startCol;
        const left = roomCol + startCol * dayW + 3;
        const width = span * dayW - 6;
        const typeLabel = blockTypeShortCode(block.block_type);
        const tooltipText = block.reason
          ? `${typeLabel}: ${block.reason} (${block.start_date} – ${block.end_date})`
          : `${typeLabel} (${block.start_date} – ${block.end_date})`;

        return (
          <Tooltip key={`block-${block.id}`} title={tooltipText} arrow>
            <Box
              component="button"
              type="button"
              onClick={(e) => onBlockClick(e, block)}
              aria-label={tooltipText}
              sx={{
                position: 'absolute',
                left,
                top: ROW_PAD_Y,
                height: Math.max(LANE_H - 10, rowHeight - ROW_PAD_Y * 2),
                width,
                border: '2px dashed var(--hotel-error)',
                borderRadius: '5px',
                backgroundImage:
                  'repeating-linear-gradient(135deg, color-mix(in srgb, var(--hotel-error) 22%, transparent) 0 8px, color-mix(in srgb, var(--hotel-error) 6%, transparent) 8px 16px)',
                bgcolor: 'transparent',
                color: 'var(--hotel-error)',
                px: 0.75,
                py: 0.5,
                cursor: 'pointer',
                zIndex: 5,
                display: 'flex',
                alignItems: 'center',
                gap: 0.5,
                overflow: 'hidden',
                textAlign: 'left',
                font: 'inherit',
                '&:hover': { filter: 'brightness(0.95)' },
              }}
            >
              <BlockIcon sx={{ fontSize: 16, flexShrink: 0 }} />
              {width >= 48 && (
                <Box sx={{ minWidth: 0 }}>
                  <Typography
                    sx={{
                      fontFamily: "'Caveat', cursive",
                      fontSize: 16,
                      fontWeight: 800,
                      lineHeight: 1.05,
                      color: 'var(--hotel-error)',
                      whiteSpace: 'nowrap',
                      overflow: 'hidden',
                      textOverflow: 'ellipsis',
                    }}
                  >
                    {typeLabel}
                  </Typography>
                  {width > 95 && block.reason && (
                    <Typography
                      sx={{
                        fontFamily: "'Caveat', cursive",
                        fontSize: 13,
                        lineHeight: 1.05,
                        color: PALETTE.ink,
                        whiteSpace: 'nowrap',
                        overflow: 'hidden',
                        textOverflow: 'ellipsis',
                      }}
                    >
                      {block.reason}
                    </Typography>
                  )}
                </Box>
              )}
            </Box>
          </Tooltip>
        );
      })}

      {/* Booking bars */}
      {roomBookingBars.map((b) => {
        const span = b.endCol - b.startCol;
        const sc = statusBarColors(b.status, b.is_complimentary);
        const left = roomCol + b.startCol * dayW + 4;
        const width = span * dayW - 8;
        const showText = width >= 36;
        const showSubtext = width > 90;
        const showRate = width > 160;
        const isSynthetic = String(b.id).startsWith('synthetic-');

        return (
          <Box
            key={b.id}
            onMouseEnter={(e) => onBarMouseEnter(e, b)}
            onMouseLeave={onBarMouseLeave}
            onClick={(e) => onBarClick(e, b)}
            sx={{
              position: 'absolute',
              left,
              top: ROW_PAD_Y + b.lane * LANE_H,
              height: LANE_H - 10,
              width,
              bgcolor: sc.bg,
              border: `2px solid ${sc.border}`,
              borderRadius: '5px',
              px: 1,
              py: 0.5,
              cursor: 'pointer',
              overflow: 'hidden',
              zIndex: 4,
              display: 'flex',
              flexDirection: 'row',
              alignItems: 'center',
              gap: 0.25,
              transition: 'filter 0.15s',
              background: isSynthetic
                ? `repeating-linear-gradient(45deg, ${sc.bg} 0 8px, color-mix(in srgb, ${sc.bg} 55%, transparent) 8px 16px)`
                : sc.bg,
              '&:hover': { filter: 'brightness(1.05)' },
            }}
          >
            {showText && (
              <Box sx={{ flex: 1, minWidth: 0, display: 'flex', flexDirection: 'column', justifyContent: 'center' }}>
                <Typography
                  sx={{
                    fontFamily: "'Caveat', cursive",
                    fontSize: width < 72 ? 14 : 18,
                    fontWeight: 700,
                    color: PALETTE.ink,
                    lineHeight: 1.05,
                    whiteSpace: 'nowrap',
                    overflow: 'hidden',
                    textOverflow: 'ellipsis',
                  }}
                >
                  {b.guest_name}
                </Typography>
                {showSubtext && (
                  <Typography
                    sx={{
                      fontFamily: "'Caveat', cursive",
                      fontSize: 14,
                      color: PALETTE.inkSubtle,
                      lineHeight: 1.1,
                    }}
                  >
                    {b.is_complimentary
                      ? t('timeline.complimentaryBar', { count: b.complimentary_nights || 0 })
                      : (['confirmed', 'pending', 'pending_payment', 'pending_confirmation', 'reserved', 'reserved_dirty'].includes(b.status)
                        ? t('timeline.reservedRange', { range: formatHoldRange(b.check_in_date, b.check_out_date) })
                        : getLocalizedStatusLabel(t, b.status))}
                  </Typography>
                )}
                {showRate && isPositiveMoney(b.price_per_night) && !b.is_complimentary && (
                  <Typography
                    sx={{
                      fontFamily: "'Caveat', cursive",
                      fontSize: 14,
                      color: PALETTE.inkSubtle,
                      lineHeight: 1.1,
                    }}
                  >
                    {formatCurrency(toMoneyNumber(b.price_per_night))}{perNightText}
                  </Typography>
                )}
              </Box>
            )}
            {width >= 64 && (
              <CreatedByStaffIcon name={b.created_by_name} sx={{ color: PALETTE.ink }} />
            )}
          </Box>
        );
      })}
    </Box>
  );
});

const RoomReservationTimeline: React.FC = () => {
  const { t } = useTranslation('rooms');
  const { hasPermission } = useAuth();
  const canManageBlocks = hasPermission('rooms:update');
  const { format: formatCurrency } = useCurrency();
  const isPhone = useIsPhone();
  const roomCol = isPhone ? 120 : ROOM_COL;
  const dayW = isPhone ? 52 : DAY_W;

  const [error, setError] = useState<string | null>(null);
  const [daysToShow, setDaysToShow] = useState(() => (isPhone ? 7 : 14));
  // Phone defaults to a day-agenda list; the grid stays one tap away.
  const [view, setView] = useState<'grid' | 'agenda'>(isPhone ? 'agenda' : 'grid');
  const [startDate, setStartDate] = useState(() => {
    const d = new Date();
    d.setHours(0, 0, 0, 0);
    return d;
  });

  const wasmReady = useErpWasmReady();

  useEffect(() => {
    void preloadErpWasm();
  }, []);
  // Scope the timeline fetch to in-house stays plus bookings overlapping the
  // visible grid and upcoming hold window instead of downloading every historical row.
  const timelineBookingFilters = useMemo(() => {
    const today = toHotelDateString(new Date());
    const minStart = addLocalDays(today, -1);
    const viewPrev = addLocalDays(startDate, -1);
    const checkInFrom = viewPrev < minStart ? viewPrev : minStart;
    const minEnd = addLocalDays(today, 180);
    const viewEnd = addLocalDays(startDate, daysToShow);
    const checkInTo = viewEnd > minEnd ? viewEnd : minEnd;
    return {
      check_in_from: formatLocalDate(checkInFrom),
      check_in_to: formatLocalDate(checkInTo),
      include_in_house: true,
    };
  }, [daysToShow, startDate]);
  const roomsQuery = useRooms();
  const bookingsQuery = useBookingsWithDetails(timelineBookingFilters);
  const roomBlocksQuery = useRoomBlocks({ status: 'active' });
  const releaseBlockMutation = useReleaseRoomBlock();

  // Hover popover (rich booking details)
  const [popoverAnchor, setPopoverAnchor] = useState<HTMLElement | null>(null);
  const [hoveredBooking, setHoveredBooking] = useState<TimelineBooking | null>(null);
  const [blockPopoverAnchor, setBlockPopoverAnchor] = useState<HTMLElement | null>(null);
  const [selectedBlock, setSelectedBlock] = useState<RoomBlockWithDetails | null>(null);
  const popoverTimeoutRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const loadData = useCallback(async () => {
    setError(null);
    try {
      await Promise.all([
        roomsQuery.refetch(),
        bookingsQuery.refetch(),
        roomBlocksQuery.refetch(),
      ]);
    } catch (err) {
      setError(errorMessage(err, t('timeline.errorLoad')));
    }
  }, [bookingsQuery, roomBlocksQuery, roomsQuery, t]);

  useEffect(() => {
    const interval = setInterval(loadData, 30000);
    return () => clearInterval(interval);
  }, [loadData]);

  const rooms = useMemo(() => {
    return [...(roomsQuery.data ?? [])].sort((a, b) => {
      const na = parseInt(a.room_number);
      const nb = parseInt(b.room_number);
      return na - nb;
    });
  }, [roomsQuery.data]);

  // Soonest active hold per room, from the full booking payload — not the
  // window-filtered bars — so a reservation past the visible grid still shows.
  const holdRangeByRoomId = useMemo(() => {
    const byRoom = new Map<string, BookingWithDetails[]>();
    for (const booking of bookingsQuery.data ?? []) {
      const roomId = String(booking.room_id);
      const list = byRoom.get(roomId);
      if (list) list.push(booking);
      else byRoom.set(roomId, [booking]);
    }
    const ranges = new Map<string, string>();
    for (const [roomId, list] of byRoom) {
      const hold = selectSoonestHoldingBooking(list, roomId);
      if (hold?.check_in_date && hold.check_out_date) {
        ranges.set(roomId, formatHoldRange(hold.check_in_date, hold.check_out_date));
      }
    }
    return ranges;
  }, [bookingsQuery.data]);

  const roomsById = useMemo(() => new Map(rooms.map((r) => [String(r.id), r])), [rooms]);

  const { bookingCount, bookingsByRoomId, roomLayoutsById, agenda } = useMemo(() => {
    const roomsData = roomsQuery.data ?? [];
    const bookingsData = bookingsQuery.data ?? [];
    const bookingMetaById = new Map<string, TimelineBooking>();

    for (const b of bookingsData) {
      bookingMetaById.set(String(b.id), {
        id: b.id,
        booking_number: b.booking_number,
        room_id: b.room_id,
        room_number: b.room_number,
        room_type: b.room_type,
        guest_name: b.guest_name || t('upcoming.unknownGuest'),
        guest_email: b.guest_email,
        guest_phone: b.guest_phone,
        check_in_date: b.check_in_date,
        check_out_date: b.check_out_date,
        status: b.status as string,
        payment_status: b.payment_status as string,
        payment_method: b.payment_method,
        total_amount: b.total_amount,
        price_per_night: b.price_per_night,
        number_of_nights: b.number_of_nights,
        deposit_amount: b.deposit_amount,
        deposit_paid: b.deposit_paid,
        special_requests: b.special_requests,
        is_complimentary: b.is_complimentary,
        complimentary_nights: b.complimentary_nights,
        complimentary_start_date: b.complimentary_start_date,
        complimentary_end_date: b.complimentary_end_date,
        complimentary_reason: b.complimentary_reason,
        number_of_guests: b.number_of_guests,
        extra_bed_count: b.extra_bed_count,
        extra_bed_charge: b.extra_bed_charge,
        company_name: b.company_name,
        rate_code: b.rate_code,
        created_by_name: b.created_by_name,
      });
    }

    void wasmReady;
    const layoutOut = layoutReservationTimeline({
      rooms: roomsData.map((r: Room) => ({
        id: gridRoomKey(r.id) ?? String(r.id),
        roomNumber: String(r.room_number),
        status: r.status,
        reservedStartDate: r.reserved_start_date ?? undefined,
        reservedEndDate: r.reserved_end_date ?? undefined,
      })),
      bookings: bookingsData.map((b: BookingWithDetails) => ({
        id: String(b.id),
        roomId: gridRoomKey(b.room_id) ?? String(b.room_id),
        roomNumber: b.room_number ?? undefined,
        checkInDate: b.check_in_date,
        checkOutDate: b.check_out_date,
        status: String(b.status),
      })),
      startDate,
      daysToShow,
    });

    for (const synth of layoutOut.syntheticBookings) {
      bookingMetaById.set(synth.id, {
        id: synth.id,
        room_id: synth.roomId,
        room_number: roomsById.get(synth.roomId)?.room_number,
        guest_name: t('timeline.walkInGuest'),
        check_in_date: synth.checkInDate,
        check_out_date: synth.checkOutDate,
        status: synth.status,
      });
    }

    const byRoom = new Map<string, TimelineBooking[]>();
    const layouts = new Map<string, { bars: TimelineBookingBar[]; laneCount: number }>();
    let bookingCount = 0;

    for (const [roomId, rl] of layoutOut.roomLayoutsById) {
      const bars: TimelineBookingBar[] = [];
      const roomEntries: TimelineBooking[] = [];
      for (const bar of rl.bars) {
        const meta = bookingMetaById.get(bar.id);
        if (!meta) continue;
        roomEntries.push(meta);
        bars.push({
          ...meta,
          startCol: bar.startCol,
          endCol: bar.endCol,
          lane: bar.lane,
        });
      }
      bookingCount += roomEntries.length;
      if (roomEntries.length > 0) {
        byRoom.set(roomId, roomEntries);
      }
      layouts.set(roomId, { bars, laneCount: rl.laneCount });
    }

    const mapIds = (ids: string[]): TimelineBooking[] => {
      const list: TimelineBooking[] = [];
      for (const id of ids) {
        const meta = bookingMetaById.get(id);
        if (meta) list.push(meta);
      }
      return list;
    };

    const vacant: Room[] = [];
    for (const roomId of layoutOut.agenda.vacantRoomIds) {
      const room = roomsById.get(roomId);
      if (room) vacant.push(room);
    }

    return {
      bookingCount,
      bookingsByRoomId: byRoom,
      roomLayoutsById: layouts,
      agenda: {
        arriving: mapIds(layoutOut.agenda.arrivingIds),
        departing: mapIds(layoutOut.agenda.departingIds),
        staying: mapIds(layoutOut.agenda.stayingIds),
        vacant,
      },
    };
  }, [bookingsQuery.data, daysToShow, roomsById, roomsQuery.data, startDate, t, wasmReady]);

  const showAgenda = isPhone && view === 'agenda';

  const loading = roomsQuery.isPending || bookingsQuery.isPending;
  const queryError = roomsQuery.error || bookingsQuery.error;
  const effectiveError = error || (queryError instanceof Error ? queryError.message : null);

  const dates = useMemo(() => {
    const arr: Date[] = [];
    for (let i = 0; i < daysToShow; i++) {
      const d = new Date(startDate);
      d.setDate(d.getDate() + i);
      arr.push(d);
    }
    return arr;
  }, [daysToShow, startDate]);

  useEffect(() => {
    return () => {
      if (popoverTimeoutRef.current) clearTimeout(popoverTimeoutRef.current);
    };
  }, []);

  const goToPreviousWeek = () => {
    const d = new Date(startDate);
    d.setDate(d.getDate() - (showAgenda ? 1 : 7));
    setStartDate(d);
  };
  const goToNextWeek = () => {
    const d = new Date(startDate);
    d.setDate(d.getDate() + (showAgenda ? 1 : 7));
    setStartDate(d);
  };
  const goToToday = () => {
    const d = new Date();
    d.setHours(0, 0, 0, 0);
    setStartDate(d);
  };

  const handleBarMouseEnter = useCallback((e: React.MouseEvent<HTMLElement>, booking: TimelineBooking) => {
    if (popoverTimeoutRef.current) clearTimeout(popoverTimeoutRef.current);
    const target = e.currentTarget;
    popoverTimeoutRef.current = setTimeout(() => {
      setPopoverAnchor(target);
      setHoveredBooking(booking);
    }, 250);
  }, []);
  const handleBarMouseLeave = useCallback(() => {
    if (popoverTimeoutRef.current) clearTimeout(popoverTimeoutRef.current);
    popoverTimeoutRef.current = setTimeout(() => {
      setPopoverAnchor(null);
      setHoveredBooking(null);
    }, 150);
  }, []);
  const handlePopoverMouseEnter = useCallback(() => {
    if (popoverTimeoutRef.current) clearTimeout(popoverTimeoutRef.current);
  }, []);
  const handlePopoverMouseLeave = useCallback(() => {
    setPopoverAnchor(null);
    setHoveredBooking(null);
  }, []);
  // Tap opens details immediately — hover delays are unreliable on touch.
  const handleBarClick = useCallback((e: React.MouseEvent<HTMLElement>, booking: TimelineBooking) => {
    if (popoverTimeoutRef.current) clearTimeout(popoverTimeoutRef.current);
    setBlockPopoverAnchor(null);
    setSelectedBlock(null);
    setPopoverAnchor(e.currentTarget);
    setHoveredBooking(booking);
  }, []);

  const handleBlockClick = useCallback((e: React.MouseEvent<HTMLElement>, block: RoomBlockWithDetails) => {
    if (popoverTimeoutRef.current) clearTimeout(popoverTimeoutRef.current);
    setPopoverAnchor(null);
    setHoveredBooking(null);
    setBlockPopoverAnchor(e.currentTarget);
    setSelectedBlock(block);
  }, []);

  const handleCloseBlockPopover = useCallback(() => {
    setBlockPopoverAnchor(null);
    setSelectedBlock(null);
  }, []);

  const handleReleaseSelectedBlock = useCallback(async () => {
    if (!selectedBlock) return;
    try {
      await releaseBlockMutation.mutateAsync(selectedBlock.id);
      handleCloseBlockPopover();
    } catch (err) {
      setError(errorMessage(err, t('timeline.unblockFailed')));
    }
  }, [handleCloseBlockPopover, releaseBlockMutation, selectedBlock, t]);

  const blockBarsByRoomId = useMemo(() => {
    const map = new Map<string, TimelineRoomBlockBar[]>();
    for (const block of roomBlocksQuery.data ?? []) {
      if (block.status !== 'active') continue;
      const roomKey = gridRoomKey(block.room_id);
      if (!roomKey) continue;
      const rawStart = calendarDayOffset(startDate, block.start_date);
      const rawEnd = calendarDayOffset(startDate, block.end_date) + 1; // end_date is inclusive
      const startCol = Math.max(0, rawStart);
      const endCol = Math.min(daysToShow, rawEnd);
      if (endCol <= startCol) continue;
      const list = map.get(roomKey);
      const bar: TimelineRoomBlockBar = { block, startCol, endCol };
      if (list) list.push(bar);
      else map.set(roomKey, [bar]);
    }
    return map;
  }, [daysToShow, roomBlocksQuery.data, startDate]);

  const totalGridWidth = roomCol + dayW * daysToShow;
  const todayKey = toHotelDateString(new Date());
  const today = useMemo(() => {
    const d = new Date();
    d.setHours(0, 0, 0, 0);
    return d;
  // eslint-disable-next-line react-hooks/exhaustive-deps -- recompute midnight Date only when the hotel calendar date rolls over
  }, [todayKey]);

  const todayColIndex = useMemo(
    () => dates.findIndex((d) => sameDay(d, today)),
    [dates, today]
  );

  const gridBg = useMemo(
    () =>
      `repeating-linear-gradient(to right, transparent 0, transparent ${dayW - 1}px, ${PALETTE.rowDivider} ${dayW - 1}px, ${PALETTE.rowDivider} ${dayW}px), repeating-linear-gradient(to right, transparent 0, transparent ${dayW}px, ${PALETTE.zebra} ${dayW}px, ${PALETTE.zebra} ${dayW * 2}px)`,
    [dayW]
  );

  const rangeLabel = (() => {
    const last = dates[dates.length - 1];
    if (!last) return '';
    const sameYear = startDate.getFullYear() === last.getFullYear();
    const left = dateFormatter({ month: 'short', day: 'numeric' }).format(startDate);
    const right = dateFormatter(sameYear ? { month: 'short', day: 'numeric' } : { month: 'short', day: 'numeric', year: 'numeric' }).format(last);
    return `${left} – ${right}, ${last.getFullYear()}`;
  })();

  const agendaLabel = dateFormatter({
    weekday: 'short',
    month: 'short',
    day: 'numeric',
  }).format(startDate);

  // Status pill colors for legend (matches statusBarColors above).
  const LEGEND = useMemo<Array<{ label: string; color: string; hatched?: boolean }>>(() => [
    { label: getLocalizedStatusLabel(t, 'occupied'), color: 'var(--hotel-warning)' },
    { label: getLocalizedStatusLabel(t, 'reserved'), color: 'var(--hotel-info)' },
    { label: getLocalizedStatusLabel(t, 'pending'), color: 'var(--hotel-chart-4)' },
    { label: t('timeline.legendComplimentary'), color: 'var(--hotel-success)' },
    { label: t('timeline.legendBlocked'), color: 'var(--hotel-error-bg)', hatched: true },
  ], [t]);

  return (
    <Box
      sx={{
        p: { xs: 0, sm: 2, md: 4 },
        bgcolor: PALETTE.pageBg,
        minHeight: '100vh',
        fontFamily: "'Caveat', cursive",
      }}
    >
      <Box
        sx={{
          bgcolor: PALETTE.panelBg,
          border: `2.5px solid ${PALETTE.ink}`,
          borderRadius: '8px',
          boxShadow: `4px 4px 0 ${PALETTE.ink}`,
          overflow: 'hidden',
        }}
      >
        {/* ── Header bar ── */}
        <Box
          sx={{
            bgcolor: PALETTE.headerBg,
            borderBottom: `2px solid ${PALETTE.ink}`,
            px: 2,
            py: 1.25,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            flexWrap: 'wrap',
            gap: 2,
            fontFamily: "'Caveat', cursive",
          }}
        >
          <Box>
            <Typography sx={{ fontFamily: 'inherit', fontSize: 26, fontWeight: 700, color: PALETTE.ink, lineHeight: 1.1 }}>
              {t('timeline.title')}
            </Typography>
            <Typography sx={{ fontFamily: 'inherit', fontSize: 16, color: PALETTE.inkMuted, lineHeight: 1.2 }}>
              {t('timeline.summary', { rooms: rooms.length, bookings: bookingCount })}
            </Typography>
          </Box>

          <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, flexWrap: 'wrap' }}>
            {isPhone && (
              <>
                <SketchyBtn filled={view === 'agenda'} onClick={() => setView('agenda')}>{t('timeline.viewList')}</SketchyBtn>
                <SketchyBtn filled={view === 'grid'} onClick={() => setView('grid')}>{t('timeline.viewGrid')}</SketchyBtn>
              </>
            )}
            <SketchyBtn onClick={goToPreviousWeek}>‹</SketchyBtn>
            <Box
              sx={{
                fontFamily: 'inherit',
                fontSize: 17,
                border: `1.5px solid ${PALETTE.ink}`,
                borderRadius: '4px',
                px: 1.75,
                py: 0.25,
                color: PALETTE.ink,
                whiteSpace: 'nowrap',
              }}
            >
              {showAgenda ? agendaLabel : rangeLabel}
            </Box>
            <SketchyBtn onClick={goToNextWeek}>›</SketchyBtn>
            <SketchyBtn filled onClick={goToToday}>{t('common:time.today')}</SketchyBtn>

            {!showAgenda && (
              <FormControl size="small" sx={{ minWidth: 96 }}>
                <Select
                  value={daysToShow}
                  aria-label={t('timeline.daysAria')}
                  onChange={(e) => setDaysToShow(Number(e.target.value))}
                  sx={{
                    fontFamily: "'Caveat', cursive",
                    fontSize: 16,
                    bgcolor: PALETTE.panelBg,
                    borderRadius: '4px',
                    '& .MuiOutlinedInput-notchedOutline': { borderColor: PALETTE.ink, borderWidth: 1.5 },
                  }}
                >
                  <MenuItem value={7}>{t('timeline.days', { count: 7 })}</MenuItem>
                  <MenuItem value={14}>{t('timeline.days', { count: 14 })}</MenuItem>
                  <MenuItem value={30}>{t('timeline.days', { count: 30 })}</MenuItem>
                  <MenuItem value={60}>{t('timeline.days', { count: 60 })}</MenuItem>
                </Select>
              </FormControl>
            )}

            <IconButton
              onClick={loadData}
              size="small"
              aria-label={t('timeline.refreshAria')}
              sx={{ border: `1.5px solid ${PALETTE.ink}`, borderRadius: '4px', color: PALETTE.ink }}
            >
              <Refresh fontSize="small" />
            </IconButton>

            {!showAgenda && (
              <Box sx={{ display: 'flex', gap: 0.75, ml: 1, flexWrap: 'wrap' }}>
                {LEGEND.map(({ label, color, hatched }) => (
                  <Box
                    key={label}
                    sx={{
                      fontFamily: 'inherit',
                      fontSize: 14,
                      px: 1.25,
                      py: 0.25,
                      borderRadius: '20px',
                      border: hatched ? '1.5px dashed var(--hotel-error)' : `1.5px solid ${PALETTE.ink}`,
                      bgcolor: color,
                      backgroundImage: hatched ? HATCHED_LEGEND_BG : undefined,
                      color: PALETTE.ink,
                    }}
                  >
                    {label}
                  </Box>
                ))}
              </Box>
            )}
          </Box>
        </Box>

        {effectiveError && (
          <Alert severity="error" onClose={() => setError(null)} sx={{ m: 2, fontFamily: 'sans-serif' }}>
            {effectiveError}
          </Alert>
        )}

        {/* ── Grid ── */}
        {loading && rooms.length === 0 ? (
          <LogoLoader variant="page" />
        ) : showAgenda ? (
          <Box sx={{ maxHeight: 'calc(100vh - 240px)', overflow: 'auto' }}>
            {(
              [
                ['arriving', t('timeline.agendaArriving'), agenda.arriving],
                ['departing', t('timeline.agendaDeparting'), agenda.departing],
                ['inhouse', t('timeline.agendaInHouse'), agenda.staying],
              ] as const
            ).map(
              ([sectionKey, label, list]) =>
                list.length > 0 && (
                  <Box key={sectionKey}>
                    <Typography
                      sx={{
                        fontFamily: 'inherit',
                        fontSize: 15,
                        fontWeight: 700,
                        color: PALETTE.inkMuted,
                        px: 2,
                        pt: 1.5,
                        pb: 0.5,
                        textTransform: 'uppercase',
                        letterSpacing: '0.06em',
                      }}
                    >
                      {label} · {list.length}
                    </Typography>
                    {list.map((b) => {
                      const room = roomsById.get(String(b.room_id));
                      const sc = statusBarColors(b.status, b.is_complimentary);
                      return (
                        <Box
                          key={`${sectionKey}-${b.id}`}
                          onClick={(e) => handleBarClick(e, b)}
                          sx={{
                            display: 'flex',
                            alignItems: 'center',
                            gap: 1.5,
                            px: 2,
                            py: 1.1,
                            borderBottom: `1px solid ${PALETTE.rowDivider}`,
                            cursor: 'pointer',
                            '&:hover': { bgcolor: PALETTE.inkHover },
                          }}
                        >
                          <Typography
                            sx={{
                              fontFamily: 'inherit',
                              fontWeight: 700,
                              fontSize: 22,
                              color: PALETTE.ink,
                              minWidth: 46,
                            }}
                          >
                            {room?.room_number ?? b.room_number ?? '—'}
                          </Typography>
                          <Box sx={{ flex: 1, minWidth: 0 }}>
                            <Typography
                              component="div"
                              sx={{
                                fontFamily: 'inherit',
                                fontSize: 18,
                                fontWeight: 600,
                                color: PALETTE.ink,
                                lineHeight: 1.1,
                                whiteSpace: 'nowrap',
                                overflow: 'hidden',
                                textOverflow: 'ellipsis',
                              }}
                            >
                              <Box component="span" sx={{ display: 'inline-flex', alignItems: 'center', gap: 0.25, maxWidth: '100%', minWidth: 0 }}>
                                <Box component="span" sx={{ overflow: 'hidden', textOverflow: 'ellipsis' }}>{b.guest_name}</Box>
                                <CreatedByStaffIcon name={b.created_by_name} sx={{ color: PALETTE.ink }} />
                              </Box>
                            </Typography>
                            <Typography
                              sx={{
                                fontFamily: 'inherit',
                                fontSize: 14,
                                color: PALETTE.inkSubtle,
                                lineHeight: 1.15,
                                whiteSpace: 'nowrap',
                                overflow: 'hidden',
                                textOverflow: 'ellipsis',
                              }}
                            >
                              {dateFormatter({ month: 'short', day: 'numeric' }).format(parseLocalDate(b.check_in_date))}
                              {' → '}
                              {dateFormatter({ month: 'short', day: 'numeric' }).format(parseLocalDate(b.check_out_date))}
                              {b.number_of_guests ? ` · ${t('common:count.guests', { count: b.number_of_guests })}` : ''}
                            </Typography>
                          </Box>
                          <Chip
                            label={b.is_complimentary
                              ? t('timeline.legendComplimentary')
                              : (['confirmed', 'pending', 'pending_payment', 'pending_confirmation', 'reserved', 'reserved_dirty'].includes(b.status)
                                ? t('timeline.reservedRange', { range: formatHoldRange(b.check_in_date, b.check_out_date) })
                                : getLocalizedStatusLabel(t, b.status))}
                            size="small"
                            sx={{
                              fontFamily: "'Caveat', cursive",
                              fontSize: 14,
                              height: 24,
                              bgcolor: sc.bg,
                              color: PALETTE.ink,
                              border: `1.5px solid ${sc.border}`,
                            }}
                          />
                        </Box>
                      );
                    })}
                  </Box>
                ),
            )}
            {agenda.arriving.length + agenda.departing.length + agenda.staying.length === 0 && (
              <Typography
                sx={{
                  fontFamily: 'inherit',
                  fontSize: 20,
                  color: PALETTE.inkMuted,
                  textAlign: 'center',
                  py: 4,
                }}
              >
                {t('timeline.agendaEmpty')}
              </Typography>
            )}
            {agenda.vacant.length > 0 && (
              <Box sx={{ px: 2, pt: 1.5, pb: 2 }}>
                <Typography
                  sx={{
                    fontFamily: 'inherit',
                    fontSize: 15,
                    fontWeight: 700,
                    color: PALETTE.inkMuted,
                    pb: 0.75,
                    textTransform: 'uppercase',
                    letterSpacing: '0.06em',
                  }}
                >
                  {t('timeline.agendaVacant')} · {agenda.vacant.length}
                </Typography>
                <Box sx={{ display: 'flex', flexWrap: 'wrap', gap: 0.75 }}>
                  {agenda.vacant.map((r) => (
                    <Box
                      key={r.id}
                      sx={{
                        fontFamily: 'inherit',
                        fontSize: 16,
                        px: 1.25,
                        py: 0.25,
                        border: `1.5px solid ${PALETTE.rowDivider}`,
                        borderRadius: '20px',
                        color: PALETTE.inkMuted,
                      }}
                    >
                      {holdRangeByRoomId.get(String(r.id))
                        ? `${r.room_number} · ${t('timeline.reservedRange', { range: holdRangeByRoomId.get(String(r.id)) })}`
                        : r.room_number}
                    </Box>
                  ))}
                </Box>
              </Box>
            )}
          </Box>
        ) : (
          <Box sx={{ position: 'relative', overflow: 'auto', maxHeight: 'calc(100vh - 240px)' }}>
            <Box sx={{ width: totalGridWidth, position: 'relative' }}>
              {/* Day header row (sticky) */}
              <Box
                sx={{
                  display: 'flex',
                  borderBottom: `2px solid ${PALETTE.ink}`,
                  bgcolor: PALETTE.headerBg,
                  position: 'sticky',
                  top: 0,
                  zIndex: 10,
                }}
              >
                <Box
                  sx={{
                    width: roomCol,
                    flexShrink: 0,
                    px: isPhone ? 1 : 1.75,
                    py: 1,
                    borderRight: `2px solid ${PALETTE.ink}`,
                    position: 'sticky',
                    left: 0,
                    bgcolor: PALETTE.headerBg,
                    zIndex: 11,
                  }}
                >
                  <Typography sx={{ fontFamily: 'inherit', fontSize: 16, color: PALETTE.inkMuted }}>{t('fields.room')}</Typography>
                </Box>
                {dates.map((d, i) => {
                  const isToday = sameDay(d, today);
                  return (
                    <Box
                      key={i}
                      sx={{
                        width: dayW,
                        flexShrink: 0,
                        textAlign: 'center',
                        py: 0.75,
                        borderRight: `1px solid ${PALETTE.rowDivider}`,
                        bgcolor: isToday ? 'color-mix(in srgb, var(--hotel-primary) 10%, transparent)' : 'transparent',
                      }}
                    >
                      <Typography sx={{ fontFamily: 'inherit', fontSize: isPhone ? 11 : 13, color: isToday ? PALETTE.todayAccent : PALETTE.inkMuted, lineHeight: 1.1, whiteSpace: 'nowrap', overflow: 'hidden' }}>
                        {isPhone
                          ? dateFormatter({ weekday: 'narrow' }).format(d)
                          : `${dateFormatter({ weekday: 'short' }).format(d)} · ${dateFormatter({ month: 'short' }).format(d)}`}
                      </Typography>
                      <Typography
                        sx={{
                          fontFamily: 'inherit',
                          fontSize: isPhone ? 20 : 24,
                          lineHeight: 1.05,
                          fontWeight: isToday ? 700 : 400,
                          color: isToday ? PALETTE.todayAccent : PALETTE.ink,
                        }}
                      >
                        {d.getDate()}
                      </Typography>
                      {isToday && !isPhone && (
                        <Typography sx={{ fontFamily: 'inherit', fontSize: 12, color: PALETTE.todayAccent, mt: '-2px' }}>
                          {t('common:time.today')}
                        </Typography>
                      )}
                    </Box>
                  );
                })}
              </Box>

              {/* Room rows */}
              {rooms.map((room) => {
                const roomGridKey = gridRoomKey(room.id);
                const roomBookings = roomGridKey
                  ? (bookingsByRoomId.get(roomGridKey) ?? EMPTY_TIMELINE_BOOKINGS)
                  : EMPTY_TIMELINE_BOOKINGS;
                const { bars: roomBookingBars, laneCount } = roomGridKey
                  ? (roomLayoutsById.get(roomGridKey) ?? EMPTY_ROOM_LAYOUT)
                  : EMPTY_ROOM_LAYOUT;
                const roomBlockBars = roomGridKey
                  ? (blockBarsByRoomId.get(roomGridKey) ?? EMPTY_TIMELINE_BLOCK_BARS)
                  : EMPTY_TIMELINE_BLOCK_BARS;
                const holdRange = holdRangeByRoomId.get(String(room.id));
                const reservedHoldLabel = holdRange
                  ? t('timeline.reservedRange', { range: holdRange })
                  : undefined;
                return (
                  <TimelineRoomRow
                    key={room.id}
                    room={room}
                    roomCol={roomCol}
                    dayW={dayW}
                    isPhone={isPhone}
                    roomBookings={roomBookings}
                    roomBookingBars={roomBookingBars}
                    roomBlockBars={roomBlockBars}
                    laneCount={laneCount}
                    holdRange={holdRange}
                    reservedHoldLabel={reservedHoldLabel}
                    perNightText={t('config.perNight')}
                    todayColIndex={todayColIndex}
                    gridBg={gridBg}
                    onBarMouseEnter={handleBarMouseEnter}
                    onBarMouseLeave={handleBarMouseLeave}
                    onBarClick={handleBarClick}
                    onBlockClick={handleBlockClick}
                  />
                );
              })}

              {rooms.length === 0 && !loading && (
                <Box sx={{ p: 6, textAlign: 'center' }}>
                  <Typography sx={{ fontFamily: "'Caveat', cursive", fontSize: 20, color: PALETTE.inkMuted }}>
                    {t('timeline.noRooms')}
                  </Typography>
                </Box>
              )}
            </Box>
          </Box>
        )}
      </Box>
      {/* ── Booking detail sheet (phone) / popover (desktop) ── */}
      {(() => {
        if (!hoveredBooking) return null;
        const detailsBody = (
          <Box sx={{ p: { xs: 0, sm: 2 } }}>
            <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', mb: 1 }}>
              <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
                <Person sx={{ fontSize: 20, color: PALETTE.ink }} />
                <Typography sx={{ fontWeight: 700, fontSize: 17 }}>{hoveredBooking.guest_name}</Typography>
              </Box>
              {hoveredBooking.booking_number && (
                <Chip
                  label={hoveredBooking.booking_number}
                  size="small"
                  sx={{
                    fontSize: '0.65rem',
                    height: 20,
                    bgcolor: PALETTE.inkWash,
                    color: PALETTE.ink,
                    fontWeight: 600,
                  }}
                />
              )}
            </Box>

            {hoveredBooking.created_by_name?.trim() && (
              <Typography variant="body2" sx={{ color: PALETTE.inkSubtle, mb: 0.5 }}>
                {t('card.createdBy', { name: hoveredBooking.created_by_name.trim() })}
              </Typography>
            )}

            <Divider sx={{ my: 1, borderColor: PALETTE.rowDivider }} />

            <Box sx={{ display: 'flex', flexDirection: 'column', gap: 0.5, mb: 1 }}>
              {hoveredBooking.guest_email && (
                <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
                  <Email sx={{ fontSize: 16, color: PALETTE.inkMuted }} />
                  <Typography variant="body2" sx={{ color: PALETTE.inkSubtle }}>
                    {hoveredBooking.guest_email}
                  </Typography>
                </Box>
              )}
              {hoveredBooking.guest_phone && (
                <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
                  <Phone sx={{ fontSize: 16, color: PALETTE.inkMuted }} />
                  <Typography variant="body2" sx={{ color: PALETTE.inkSubtle }}>
                    {hoveredBooking.guest_phone}
                  </Typography>
                </Box>
              )}
            </Box>

            <Paper
              elevation={0}
              sx={{
                p: 1.25,
                bgcolor: PALETTE.headerBg,
                border: `1px solid ${PALETTE.rowDivider}`,
                borderRadius: '4px',
                mb: 1,
              }}
            >
              <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, mb: 0.75 }}>
                <CalendarToday sx={{ fontSize: 16, color: PALETTE.ink }} />
                <Typography variant="body2" sx={{ fontWeight: 600 }}>
                  {dateFormatter({ weekday: 'short', month: 'short', day: 'numeric' }).format(parseLocalDate(hoveredBooking.check_in_date))}
                  {' → '}
                  {dateFormatter({ weekday: 'short', month: 'short', day: 'numeric' }).format(parseLocalDate(hoveredBooking.check_out_date))}
                </Typography>
              </Box>
              <Box sx={{ display: 'flex', gap: 2 }}>
                <Box>
                  <Typography variant="caption" sx={{
                    color: "text.secondary"
                  }}>{t('fields.nights')}</Typography>
                  <Typography variant="body2" sx={{ fontWeight: 600 }}>
                    {hoveredBooking.number_of_nights || Math.round((parseLocalDate(hoveredBooking.check_out_date).getTime() - parseLocalDate(hoveredBooking.check_in_date).getTime()) / 86400000)}
                  </Typography>
                </Box>
                {hoveredBooking.number_of_guests && (
                  <Box>
                    <Typography variant="caption" sx={{
                      color: "text.secondary"
                    }}>{t('fields.guests')}</Typography>
                    <Typography variant="body2" sx={{ fontWeight: 600 }}>
                      {hoveredBooking.number_of_guests}
                    </Typography>
                  </Box>
                )}
                {!!hoveredBooking.extra_bed_count && hoveredBooking.extra_bed_count > 0 && (
                  <Box>
                    <Typography variant="caption" sx={{
                      color: "text.secondary"
                    }}>{t('fields.extraBeds')}</Typography>
                    <Typography variant="body2" sx={{ fontWeight: 600 }}>
                      {hoveredBooking.extra_bed_count}
                    </Typography>
                  </Box>
                )}
              </Box>
            </Paper>

            <Box sx={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', mb: 0.75 }}>
              <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
                <AttachMoney sx={{ fontSize: 18, color: 'success.main' }} />
                <Box>
                  <Typography variant="body2" sx={{ fontWeight: 700, color: 'success.main' }}>
                    {formatCurrency(toMoneyNumber(hoveredBooking.total_amount))}
                  </Typography>
                  {isPositiveMoney(hoveredBooking.price_per_night) && (
                    <Typography variant="caption" sx={{
                      color: "text.secondary"
                    }}>
                      {formatCurrency(toMoneyNumber(hoveredBooking.price_per_night))}{t('config.perNight')}
                    </Typography>
                  )}
                </Box>
              </Box>
              <Box sx={{ display: 'flex', gap: 0.5 }}>
                <Chip
                  label={getLocalizedStatusLabel(t, hoveredBooking.status)}
                  size="small"
                  sx={{
                    bgcolor: `color-mix(in srgb, ${getUnifiedStatusColor(hoveredBooking.status)} 14%, transparent)`,
                    color: getUnifiedStatusColor(hoveredBooking.status),
                    border: `1px solid color-mix(in srgb, ${getUnifiedStatusColor(hoveredBooking.status)} 35%, transparent)`,
                    fontWeight: 600,
                    fontSize: '0.65rem',
                    height: 22,
                  }}
                />
                {hoveredBooking.payment_status && (
                  <Chip
                    icon={<Payment sx={{ fontSize: 14, color: 'inherit !important' }} />}
                    label={statusLabel(t, 'payment', hoveredBooking.payment_status)}
                    size="small"
                    sx={{
                      bgcolor: PALETTE.inkWash,
                      color: PALETTE.ink,
                      fontWeight: 600,
                      fontSize: '0.65rem',
                      height: 22,
                    }}
                  />
                )}
              </Box>
            </Box>

            {(isPositiveMoney(hoveredBooking.deposit_amount) || hoveredBooking.deposit_paid) && (
              <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, mb: 0.75 }}>
                <Typography variant="caption" sx={{
                  color: "text.secondary"
                }}>{t('fields.deposit')}</Typography>
                <Typography variant="body2" sx={{ fontWeight: 500 }}>
                  {formatCurrency(toMoneyNumber(hoveredBooking.deposit_amount))}
                </Typography>
                {hoveredBooking.deposit_paid && (
                  <Chip label={t('timeline.depositCollected')} size="small" color="success" sx={{ height: 18, fontSize: '0.6rem' }} />
                )}
              </Box>
            )}

            {hoveredBooking.company_name && (
              <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, mb: 0.75 }}>
                <Typography variant="caption" sx={{
                  color: "text.secondary"
                }}>{t('fields.company')}</Typography>
                <Typography variant="body2" sx={{ fontWeight: 500 }}>
                  {hoveredBooking.company_name}
                </Typography>
              </Box>
            )}

            {hoveredBooking.is_complimentary && (
              <Paper
                elevation={0}
                sx={{
                  p: 0.75,
                  bgcolor: 'var(--hotel-success-bg)',
                  border: '1px solid var(--hotel-success-border)',
                  borderRadius: '4px',
                  mb: 0.75,
                }}
              >
                <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
                  <CardGiftcard sx={{ fontSize: 16, color: 'var(--hotel-success)' }} />
                  <Typography variant="body2" sx={{ fontWeight: 600, color: 'var(--hotel-success)' }}>
                    {t('timeline.complimentaryNights', { count: hoveredBooking.complimentary_nights || 0 })}
                  </Typography>
                </Box>
                {hoveredBooking.complimentary_reason && (
                  <Typography
                    variant="caption"
                    sx={{
                      color: "text.secondary",
                      ml: 3
                    }}>
                    {hoveredBooking.complimentary_reason}
                  </Typography>
                )}
              </Paper>
            )}

            {hoveredBooking.special_requests && (
              <Box sx={{ mt: 0.75 }}>
                <Box sx={{ display: 'flex', alignItems: 'flex-start', gap: 1 }}>
                  <Notes sx={{ fontSize: 16, color: 'warning.main', mt: 0.25 }} />
                  <Box>
                    <Typography variant="caption" sx={{
                      color: "text.secondary"
                    }}>{t('fields.specialRequests')}</Typography>
                    <Typography variant="body2" sx={{ fontSize: '0.8rem' }}>
                      {hoveredBooking.special_requests}
                    </Typography>
                  </Box>
                </Box>
              </Box>
            )}
          </Box>
        );
        const bookingIdStr = String(hoveredBooking.id);
        const hasRealBooking = !bookingIdStr.startsWith('synthetic-');
        if (isPhone) {
          return (
            <BottomSheet
              open
              onClose={handlePopoverMouseLeave}
              title={hoveredBooking.guest_name}
              footer={hasRealBooking ? (
                <Button
                  fullWidth
                  variant="contained"
                  component={Link}
                  to={`/bookings/${bookingIdStr}`}
                  onClick={handlePopoverMouseLeave}
                >
                  {t('common:actions.viewDetails')}
                </Button>
              ) : undefined}
            >
              {detailsBody}
            </BottomSheet>
          );
        }
        return (
          <Popover
            open={Boolean(popoverAnchor)}
            anchorEl={popoverAnchor}
            onClose={handlePopoverMouseLeave}
            anchorOrigin={{ vertical: 'bottom', horizontal: 'center' }}
            transformOrigin={{ vertical: 'top', horizontal: 'center' }}
            disableRestoreFocus
            sx={{
              pointerEvents: 'none',
              '& .MuiPopover-paper': {
                pointerEvents: 'auto',
                border: `2px solid ${PALETTE.ink}`,
                borderRadius: '6px',
                boxShadow: `4px 4px 0 ${PALETTE.ink}`,
                maxWidth: 360,
                bgcolor: PALETTE.panelBg,
              },
            }}
            slotProps={{
              paper: {
                onMouseEnter: handlePopoverMouseEnter,
                onMouseLeave: handlePopoverMouseLeave,
              },
            }}
          >
            {detailsBody}
          </Popover>
        );
      })()}

      {/* ── Room block detail sheet (phone) / popover (desktop) ── */}
      {(() => {
        if (!selectedBlock) return null;
        const typeLabel = blockTypeShortCode(selectedBlock.block_type);
        const blockBody = (
          <Box sx={{ p: { xs: 0, sm: 2 }, minWidth: 240 }}>
            <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 1, mb: 1 }}>
              <Box sx={{ display: 'flex', alignItems: 'center', gap: 0.75 }}>
                <BlockIcon sx={{ fontSize: 18, color: 'var(--hotel-error)' }} />
                <Typography sx={{ fontWeight: 700, fontSize: 16 }}>
                  {t('timeline.blockTitle', { room: selectedBlock.room_number, type: typeLabel })}
                </Typography>
              </Box>
              <Chip size="small" color="error" variant="outlined" label={statusLabel(t, 'room', selectedBlock.block_type)} />
            </Box>
            <Typography variant="body2" color="text.secondary" sx={{ mb: 1 }}>
              {selectedBlock.start_date} → {selectedBlock.end_date}
            </Typography>
            {selectedBlock.reason && (
              <Typography variant="body2" sx={{ mb: 0.75 }}>
                {t('timeline.blockReasonWithValue', { reason: selectedBlock.reason })}
              </Typography>
            )}
            {selectedBlock.created_by_name && (
              <Typography variant="caption" color="text.secondary" sx={{ display: 'block', mb: 1 }}>
                {t('detailsDrawer.historyBy', { actor: selectedBlock.created_by_name })}
              </Typography>
            )}
            {canManageBlocks && !isPhone && (
              <Button
                fullWidth
                size="small"
                variant="outlined"
                color="error"
                startIcon={<UnblockIcon />}
                disabled={releaseBlockMutation.isPending}
                onClick={handleReleaseSelectedBlock}
                sx={{ mt: 1 }}
              >
                {releaseBlockMutation.isPending ? t('timeline.unblocking') : t('timeline.unblockAction')}
              </Button>
            )}
          </Box>
        );

        if (isPhone) {
          return (
            <BottomSheet
              open
              onClose={handleCloseBlockPopover}
              title={t('timeline.blockTitle', { room: selectedBlock.room_number, type: typeLabel })}
              footer={
                canManageBlocks ? (
                  <Button
                    fullWidth
                    variant="outlined"
                    color="error"
                    startIcon={<UnblockIcon />}
                    disabled={releaseBlockMutation.isPending}
                    onClick={handleReleaseSelectedBlock}
                  >
                    {releaseBlockMutation.isPending ? t('timeline.unblocking') : t('timeline.unblockAction')}
                  </Button>
                ) : undefined
              }
            >
              {blockBody}
            </BottomSheet>
          );
        }

        return (
          <Popover
            open={Boolean(blockPopoverAnchor)}
            anchorEl={blockPopoverAnchor}
            onClose={handleCloseBlockPopover}
            anchorOrigin={{ vertical: 'bottom', horizontal: 'center' }}
            transformOrigin={{ vertical: 'top', horizontal: 'center' }}
            sx={{
              '& .MuiPopover-paper': {
                border: `2px solid ${PALETTE.ink}`,
                borderRadius: '6px',
                boxShadow: `4px 4px 0 ${PALETTE.ink}`,
                maxWidth: 340,
                bgcolor: PALETTE.panelBg,
              },
            }}
          >
            {blockBody}
          </Popover>
        );
      })()}
    </Box>
  );
};

// Small "sketchy" pill button matching the reference's nav controls.
const SketchyBtn: React.FC<{
  children: React.ReactNode;
  onClick?: () => void;
  filled?: boolean;
}> = ({ children, onClick, filled }) => (
  <Box
    component="button"
    type="button"
    onClick={onClick}
    sx={{
      fontFamily: "'Caveat', cursive",
      fontSize: 17,
      px: 1.5,
      py: 0.25,
      borderRadius: '4px',
      cursor: 'pointer',
      border: `1.5px solid ${PALETTE.ink}`,
      bgcolor: filled ? PALETTE.ink : 'transparent',
      color: filled ? PALETTE.panelBg : PALETTE.ink,
      lineHeight: 1.2,
      userSelect: 'none',
      whiteSpace: 'nowrap',
      '@media (pointer: coarse)': {
        minHeight: 44,
        minWidth: 44,
        display: 'inline-flex',
        alignItems: 'center',
        justifyContent: 'center',
        px: 1.75,
      },
      '&:hover': { bgcolor: filled ? 'var(--hotel-primary-active)' : PALETTE.inkHover },
    }}
  >
    {children}
  </Box>
);

export default RoomReservationTimeline;
