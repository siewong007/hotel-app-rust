import type { Guest } from '../../types';
import { t as i18nT } from '../../i18n/translate';
import { csvCell } from '../../utils/csv';
import { AVATAR_PALETTE } from '../guests/constants';

/** First letters of the first two name parts — the monolith's avatar rule. */
export const initialsOf = (name: string) =>
  name
    .split(/\s+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((p) => p[0])
    .join('')
    .toUpperCase();

export const avatarFor = (id: number) => {
  const [bg, fg] = AVATAR_PALETTE[id % AVATAR_PALETTE.length];
  return { bg, fg };
};

/** Legal name for display; `nick_name` stays the primary display name. */
export const guestLegalName = (guest: Guest): string =>
  [guest.first_name, guest.last_name]
    .map((part) => part?.trim() ?? '')
    .filter(Boolean)
    .join(' ')
    .trim();

/**
 * Frontend mirror of `models::guest::display_guest_name`: the legal name is
 * used only once BOTH halves are present — a lone first name is not a legal
 * name — otherwise the nickname the guest booked under wins.
 */
export const guestDisplayName = (
  guest: Pick<Guest, 'nick_name' | 'first_name' | 'last_name'>,
): string => {
  const first = guest.first_name?.trim();
  const last = guest.last_name?.trim();
  return first && last ? `${first} ${last}` : guest.nick_name.trim();
};

/**
 * CSV for the currently visible guests. Columns match the legacy export with
 * the CRM fields (`VIP Status`, `Blacklisted`) appended — the list payload
 * carries both since the select_cols widening.
 */
const CSV_HEADER_KEYS = [
  'id',
  'name',
  'email',
  'phone',
  'icPassport',
  'guestType',
  'tourismType',
  'vipStatus',
  'blacklisted',
  'company',
  'nationality',
  'country',
  'bookings',
  'lastStay',
] as const;

export const buildGuestsCsvRows = (
  guests: Guest[],
): Array<Array<string | number | null | undefined>> => {
  const header = CSV_HEADER_KEYS.map((key) => i18nT(`csv.${key}`, undefined, 'guests'));
  const rows = guests.map((guest) => [
    guest.id,
    guest.nick_name,
    guest.email,
    guest.phone,
    guest.ic_number,
    guest.guest_type,
    guest.tourism_type,
    guest.vip_status,
    guest.is_blacklisted ? 'yes' : '',
    guest.company_name,
    guest.nationality,
    guest.country,
    guest.bookings_count ?? 0,
    guest.last_stay_date ?? '',
  ]);
  return [header, ...rows];
};

export const buildGuestsCsv = (guests: Guest[]): string =>
  buildGuestsCsvRows(guests)
    .map((row) => row.map(csvCell).join(','))
    .join('\n');

/**
 * The backend's duplicate-name guard embeds the conflicting guest in the
 * error message; parse it so the page can point the search at that row.
 */
export const duplicateGuestReference = (message: string) => {
  const match = message.match(
    /A guest with the name '([^']+)' already exists(?: \(Guest ID #(\d+)\))?/i
  );
  if (!match) return null;
  return {
    name: match[1],
    id: match[2],
  };
};
