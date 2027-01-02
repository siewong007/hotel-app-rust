import { getHotelSetting } from './hotelSettings';
import { dateFormatter, intlTag } from '../i18n/format';
import type { LocaleCode } from '../i18n/locales';

export const formatLocalDate = (date: Date = new Date()): string => {
  const year = date.getFullYear();
  const month = String(date.getMonth() + 1).padStart(2, '0');
  const day = String(date.getDate()).padStart(2, '0');

  return `${year}-${month}-${day}`;
};

export const parseLocalDate = (dateString: string): Date => {
  const [datePart] = dateString.split('T');
  const [year, month, day] = datePart.split('-').map(Number);

  return new Date(year, month - 1, day);
};

export const addLocalDays = (date: Date | string, days: number): Date => {
  const base = typeof date === 'string' ? parseLocalDate(date) : date;
  const next = new Date(base.getFullYear(), base.getMonth(), base.getDate());
  next.setDate(next.getDate() + days);

  return next;
};

// ---------------------------------------------------------------------------
// Hotel-timezone business dates
//
// timestamptz columns (e.g. customer_ledgers / customer_ledger_payments
// payment_date, created_at) arrive as Z-suffixed RFC3339 instants. The
// calendar date of an instant depends on the timezone it is read in, so
// business dates are derived in the hotel's timezone (system_settings
// 'timezone', synced into hotelSettings) — formatting with the viewer's zone
// renders dates a day off outside the hotel's UTC offset. Date-only strings
// and zone-less wall times are already hotel-local calendar values and pass
// through without timezone math.
// ---------------------------------------------------------------------------

export type BusinessDateValue = string | Date | null | undefined;

const DATE_ONLY_RE = /^(\d{4})-(\d{2})-(\d{2})$/;
const NAIVE_DATETIME_RE = /^(\d{4}-\d{2}-\d{2})[T ]\d{2}:\d{2}/;
const TRAILING_ZONE_RE = /(?:Z|z|[+-]\d{2}:?\d{2})$/;

const HOTEL_TIME_ZONE_FALLBACK = 'Asia/Kuala_Lumpur';

// configured value -> zone Intl actually accepts (bad settings fall back)
const usableTimeZones = new Map<string, string>();

export const getHotelTimeZone = (): string => {
  const raw = getHotelSetting('timezone');
  const configured = typeof raw === 'string' && raw.trim() ? raw.trim() : HOTEL_TIME_ZONE_FALLBACK;
  let usable = usableTimeZones.get(configured);
  if (!usable) {
    let probe: Intl.DateTimeFormat | undefined;
    try {
      probe = new Intl.DateTimeFormat('en-US', { timeZone: configured });
    } catch {
      probe = undefined;
    }
    usable = probe ? configured : HOTEL_TIME_ZONE_FALLBACK;
    usableTimeZones.set(configured, usable);
  }
  return usable;
};

const hotelDatePartFormatters = new Map<string, Intl.DateTimeFormat>();

const hotelDatePartFormatter = (): Intl.DateTimeFormat => {
  const timeZone = getHotelTimeZone();
  let formatter = hotelDatePartFormatters.get(timeZone);
  if (!formatter) {
    formatter = new Intl.DateTimeFormat('en-US', {
      timeZone,
      year: 'numeric',
      month: '2-digit',
      day: '2-digit',
    });
    hotelDatePartFormatters.set(timeZone, formatter);
  }
  return formatter;
};

const instantToHotelDateString = (date: Date): string => {
  if (Number.isNaN(date.getTime())) return '';
  const parts = hotelDatePartFormatter().formatToParts(date);
  const part = (type: Intl.DateTimeFormatPartTypes): string =>
    parts.find(p => p.type === type)?.value ?? '';
  const year = part('year');
  const month = part('month');
  const day = part('day');
  return year && month && day ? `${year}-${month}-${day}` : '';
};

// 'YYYY-MM-DD' of the value's calendar date in the hotel timezone ('' when unparseable).
export const toHotelDateString = (value: BusinessDateValue): string => {
  if (!value) return '';
  if (typeof value === 'string') {
    const trimmed = value.trim();
    if (DATE_ONLY_RE.test(trimmed)) return trimmed;
    const naive = NAIVE_DATETIME_RE.exec(trimmed);
    if (naive && !TRAILING_ZONE_RE.test(trimmed)) return naive[1];
    return instantToHotelDateString(new Date(trimmed));
  }
  return instantToHotelDateString(value);
};

const hotelClockFormatters = new Map<string, Intl.DateTimeFormat>();

// Minutes since hotel-local midnight for an instant (0..1439).
export const hotelMinutesOfDay = (date: Date = new Date()): number => {
  const timeZone = getHotelTimeZone();
  let formatter = hotelClockFormatters.get(timeZone);
  if (!formatter) {
    formatter = new Intl.DateTimeFormat('en-US', {
      timeZone,
      hour: '2-digit',
      minute: '2-digit',
      hourCycle: 'h23',
    });
    hotelClockFormatters.set(timeZone, formatter);
  }
  const parts = formatter.formatToParts(date);
  const hour = Number(parts.find(p => p.type === 'hour')?.value ?? 0) % 24;
  const minute = Number(parts.find(p => p.type === 'minute')?.value ?? 0);
  return hour * 60 + minute;
};

// Calendar date in the hotel timezone rendered like 'Jul 26, 2026'.
export const formatHotelDate = (value: BusinessDateValue, fallback = '-'): string => {
  const match = DATE_ONLY_RE.exec(toHotelDateString(value));
  if (!match) return fallback;
  const calendarDate = new Date(Number(match[1]), Number(match[2]) - 1, Number(match[3]));
  // Rendered in the interface language, not the viewer's browser locale: a
  // staff member reading the app in Bahasa Melayu on an en-US machine should
  // see Malay month names.
  return dateFormatter({
    year: 'numeric',
    month: 'short',
    day: 'numeric',
  }).format(calendarDate);
};

const hotelDateOnlyLocaleFormatters = new Map<string, Intl.DateTimeFormat>();
const hotelDateTimeLocaleFormatters = new Map<string, Intl.DateTimeFormat>();

const getDateOnlyLocaleFormatter = (tag: string): Intl.DateTimeFormat => {
  let formatter = hotelDateOnlyLocaleFormatters.get(tag);
  if (!formatter) {
    formatter = new Intl.DateTimeFormat(tag);
    hotelDateOnlyLocaleFormatters.set(tag, formatter);
  }
  return formatter;
};

const getDateTimeLocaleFormatter = (tag: string, timeZone?: string): Intl.DateTimeFormat => {
  const key = timeZone ? `${tag}|${timeZone}` : tag;
  let formatter = hotelDateTimeLocaleFormatters.get(key);
  if (!formatter) {
    formatter = new Intl.DateTimeFormat(tag, {
      year: 'numeric',
      month: 'numeric',
      day: 'numeric',
      hour: 'numeric',
      minute: 'numeric',
      second: 'numeric',
      ...(timeZone ? { timeZone } : {}),
    });
    hotelDateTimeLocaleFormatters.set(key, formatter);
  }
  return formatter;
};

// Date + time display: zoned instants render in the hotel timezone; zone-less
// values keep their literal wall time; date-only values render as a date.
// All three render in the active interface language (see src/i18n) unless a
// `locale` is given — PDF exports pass the document's language explicitly so
// dates match the document's other strings regardless of viewer locale.
export const formatHotelDateTime = (
  value: BusinessDateValue,
  fallback = '-',
  locale?: LocaleCode
): string => {
  if (!value) return fallback;
  const tag = intlTag(locale);
  if (typeof value === 'string') {
    const trimmed = value.trim();
    const dateOnly = DATE_ONLY_RE.exec(trimmed);
    if (dateOnly) {
      return getDateOnlyLocaleFormatter(tag).format(
        new Date(Number(dateOnly[1]), Number(dateOnly[2]) - 1, Number(dateOnly[3]))
      );
    }
    const parsed = new Date(trimmed);
    if (Number.isNaN(parsed.getTime())) return fallback;
    if (NAIVE_DATETIME_RE.test(trimmed) && !TRAILING_ZONE_RE.test(trimmed)) {
      return getDateTimeLocaleFormatter(tag).format(parsed);
    }
    return getDateTimeLocaleFormatter(tag, getHotelTimeZone()).format(parsed);
  }
  if (Number.isNaN(value.getTime())) return fallback;
  return getDateTimeLocaleFormatter(tag, getHotelTimeZone()).format(value);
};

const hotelWallPartFormatters = new Map<string, Intl.DateTimeFormat>();

const getHotelWallPartFormatter = (timeZone: string): Intl.DateTimeFormat => {
  let formatter = hotelWallPartFormatters.get(timeZone);
  if (!formatter) {
    formatter = new Intl.DateTimeFormat('en-US', {
      timeZone,
      year: 'numeric',
      month: '2-digit',
      day: '2-digit',
      hour: '2-digit',
      minute: '2-digit',
      second: '2-digit',
      hour12: false,
    });
    hotelWallPartFormatters.set(timeZone, formatter);
  }
  return formatter;
};

// Inverse of instantToHotelDateString for wall-clock targets: the UTC instant
// of `hour:minute` hotel-local on a 'YYYY-MM-DD' date (null when unparseable).
// Used when a date picker feeds a timestamptz column — anchoring at noon
// hotel-local keeps the picked calendar date on the stored instant in every
// timezone (midnight UTC drifts for hotels west of Greenwich; noon UTC drifts
// for UTC+12 and beyond).
export const toHotelInstantIso = (
  dateString: string,
  hour = 12,
  minute = 0,
): string | null => {
  const match = DATE_ONLY_RE.exec(dateString.trim());
  if (!match) return null;
  const wallParts = getHotelWallPartFormatter(getHotelTimeZone());
  const guess = Date.UTC(Number(match[1]), Number(match[2]) - 1, Number(match[3]), hour, minute);
  const wallAt = (instant: number): number => {
    const parts = wallParts.formatToParts(new Date(instant));
    const part = (type: Intl.DateTimeFormatPartTypes): number =>
      Number(parts.find(p => p.type === type)?.value ?? 0);
    const shownHour = part('hour') === 24 ? 0 : part('hour');
    return Date.UTC(
      part('year'),
      part('month') - 1,
      part('day'),
      shownHour,
      part('minute'),
      part('second'),
    );
  };

  // The offset at the initial guess can differ from the offset at the actual
  // instant when a DST transition lies between them.
  const first = guess - (wallAt(guess) - guess);
  if (wallAt(first) === guess) return new Date(first).toISOString();

  const DAY_MS = 24 * 60 * 60 * 1000;
  const offsets = new Set<number>([wallAt(first) - first]);
  for (const delta of [-2 * DAY_MS, -DAY_MS, DAY_MS, 2 * DAY_MS]) {
    offsets.add(wallAt(guess + delta) - (guess + delta));
  }
  const candidates = [...offsets].map(offset => guess - offset);
  const exact = candidates.filter(candidate => wallAt(candidate) === guess).sort((a, b) => a - b);
  if (exact.length > 0) return new Date(exact[0]).toISOString();

  // The wall time does not exist (clocks moved forward over it). Use the
  // pre-transition offset so the result moves forward past the gap.
  const forward = candidates.filter(candidate => wallAt(candidate) > guess).sort((a, b) => a - b);
  // Keep the picked calendar date even if the gap starts at midnight.
  const dayOf = (wall: number): number => Math.floor(wall / DAY_MS);
  const sameDay = [...forward, ...candidates].find(
    candidate => dayOf(wallAt(candidate)) === dayOf(guess),
  );
  return new Date(sameDay ?? forward[0] ?? first).toISOString();
};

// True once the hotel calendar has moved past the value's date (the day itself
// does not count as past) — viewer-timezone independent.
export const isHotelDatePast = (value: BusinessDateValue): boolean => {
  const target = toHotelDateString(value);
  if (!target) return false;
  const today = toHotelDateString(new Date());
  return today !== '' && target < today;
};
