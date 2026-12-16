import type { StatusTone } from '../../components';

export const EVENT_TYPES = [
  'conference',
  'wedding',
  'banquet',
  'meeting',
  'seminar',
  'private_party',
  'hotel_hosted',
  'other',
] as const;

export const SETUP_STYLES = [
  'theater',
  'banquet',
  'classroom',
  'boardroom',
  'cocktail',
  'custom',
] as const;

export const EVENT_STATUSES = [
  'inquiry',
  'tentative',
  'confirmed',
  'in_progress',
  'completed',
  'cancelled',
] as const;

export const EVENT_STATUS_TONE: Record<string, StatusTone> = {
  inquiry: 'neutral',
  tentative: 'warning',
  confirmed: 'info',
  in_progress: 'primary',
  completed: 'success',
  cancelled: 'error',
};

export const VENUE_TYPES = [
  'ballroom',
  'conference_room',
  'meeting_room',
  'boardroom',
  'banquet_hall',
  'rooftop',
  'outdoor',
  'other',
] as const;

export const VENUE_STATUSES = ['active', 'maintenance', 'inactive'] as const;

export const VENUE_STATUS_TONE: Record<string, StatusTone> = {
  active: 'success',
  maintenance: 'warning',
  inactive: 'neutral',
};

export const LINE_ITEM_CATEGORIES = [
  'venue',
  'catering',
  'av_equipment',
  'decor',
  'staffing',
  'other',
] as const;

export const TASK_DEPARTMENTS = [
  'banquet',
  'av',
  'housekeeping',
  'front_desk',
  'kitchen',
  'security',
] as const;

export const TASK_STATUSES = [
  'pending',
  'in_progress',
  'completed',
  'cancelled',
] as const;

export const TASK_STATUS_TONE: Record<string, StatusTone> = {
  pending: 'warning',
  in_progress: 'info',
  completed: 'success',
  cancelled: 'neutral',
};

export const LEDGER_FOLIO_TYPES = ['city_ledger', 'master_folio'] as const;

export function toDateTimeLocalInput(iso?: string | null): string {
  const date = iso ? new Date(iso) : new Date();
  if (Number.isNaN(date.getTime())) return '';
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

export function fromDateTimeLocalInput(value: string): string | null {
  if (!value.trim()) return null;
  const parsed = new Date(value);
  return Number.isNaN(parsed.getTime()) ? null : parsed.toISOString();
}
