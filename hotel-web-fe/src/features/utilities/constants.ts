import type { StatusTone } from '../../components';

export const UTILITY_TYPES = [
  'electricity',
  'water',
  'gas',
  'internet',
  'chilled_water',
  'solar',
  'waste',
] as const;

export const UTILITY_UNITS = ['kWh', 'm3', 'L', 'GB'] as const;

export const UTILITY_SCOPES = ['property', 'zone', 'floor', 'room'] as const;

export const BILL_STATUSES = [
  'pending',
  'approved',
  'paid',
  'overdue',
  'cancelled',
] as const;

export const BILL_STATUS_TONE: Record<string, StatusTone> = {
  pending: 'warning',
  approved: 'info',
  paid: 'success',
  overdue: 'error',
  cancelled: 'neutral',
};

export const UTILITY_TYPE_COLORS: Record<string, string> = {
  electricity: '#f59e0b',
  water: '#0ea5e9',
  gas: '#ef4444',
  internet: '#8b5cf6',
  chilled_water: '#06b6d4',
  solar: '#10b981',
  solar_offset: '#10b981',
  waste: '#64748b',
};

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
